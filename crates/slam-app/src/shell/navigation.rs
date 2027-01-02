//! Moves between the screens and their storyboards (ADR-0236).

use super::*;

/// Where the main menu draws its logo now, centre and size: moved with the pointer and
/// beating, so that the intro hands it over and the exit takes it without a jump.
pub(super) fn shown_logo(menu: &slam_ui::menu::MenuSnapshot, map: &Affine) -> ([f32; 2], f32) {
    (
        map.apply(menu.logo_centre),
        menu.logo_size * menu.logo.scale,
    )
}

/// Where the flying logo `place` is drawn: `share` of the way to where the main menu would
/// draw it, moved with the pointer, so that it leaves the menu and lands there without a jump.
pub(super) fn flying_logo_centre(place: &LogoPlace, share: f32, map: &Affine) -> [f32; 2] {
    let moved = map.apply(place.centre);
    std::array::from_fn(|i| place.centre[i] * (1.0 - share) + moved[i] * share)
}

impl ShellState {
    /// Keeps a flight to the main menu on the menu's logo, which the player may have set
    /// moving meanwhile.
    pub(super) fn aim_logo_flight(&mut self, now_ns: u64) {
        if let (Some(flight), AppScreen::Menu(menu)) = (&mut self.logo_flight, self.stack.top()) {
            (flight.to.centre, flight.to.size) = menu.logo_at(&self.layout, now_ns);
        }
    }

    pub fn finish_loading(&mut self, now_ns: u64, started: Option<u64>) {
        self.set_loading(false);
        if let Some(id) = started {
            let play = AppScreen::Play(id);
            if matches!(self.stack.top(), AppScreen::Loader(_)) {
                self.replace_loader(play, now_ns);
                return;
            }
            self.soft_start = None;
            let nav = if matches!(self.stack.top(), AppScreen::Results(_)) {
                Nav::Replace(play)
            } else {
                Nav::Push(play)
            };
            // A full stack cannot happen from the song select or the results: the play
            // would be unreachable then, so the shell's depth leaves room for it.
            self.navigate_screens(nav, now_ns);
        } else if matches!(self.stack.top(), AppScreen::Loader(_)) {
            // Not started: back to the song select.
            self.commit_loader_now();
            self.navigate_screens(Nav::Pop, now_ns);
        }
    }

    /// Applies `nav` at `now_ns` with the storyboard of the pair of screens, if it has one,
    /// and flies the logo between them (ADR-0210). Navigation: allocates what the screens do.
    pub(super) fn navigate_screens(&mut self, nav: Nav<AppScreen>, now_ns: u64) -> Navigated {
        let from_settings = matches!(nav, Nav::Pop)
            && matches!(
                self.stack.top(),
                AppScreen::SkinBuilder(_) | AppScreen::HudLayouts(_)
            );
        let from = ScreenKind::of(self.stack.top());
        let to = match &nav {
            Nav::Push(screen) | Nav::Replace(screen) => ScreenKind::of(screen),
            Nav::Pop => match self.stack.depth().checked_sub(2) {
                Some(_) => self.below_top_kind(),
                None => ScreenKind::Other,
            },
            Nav::Exit => ScreenKind::Other,
        };
        let mut board = storyboard(from, to);
        // SLAM's menu needs the time to fly apart (ADR-0260).
        if (from, to) == (ScreenKind::Play, ScreenKind::SongSelect)
            && self.play_menu
            && self.theme.animations == slam_ui::theme::Animations::Full
            && self.live_settings().gameplay.pause_menu_style
                == crate::settings::PauseMenuStyle::Slam
        {
            board = Some(slam_ui::choreography::PLAY_SCATTER_MS);
        }
        // Where the logo starts, read before the screens change.
        let corner = LogoPlace {
            centre: self.song_layout.logo_centre,
            size: self.song_layout.logo_size,
            opacity: 1.0,
        };
        let menu_logo = |state: &ShellState| match state.stack.top() {
            AppScreen::Menu(menu) => {
                let shown = menu.snapshot(&state.layout, now_ns);
                Some(LogoPlace {
                    centre: shown.logo_centre,
                    size: shown.logo_size,
                    opacity: 1.0,
                })
            }
            _ => None,
        };
        // Where the screen before play holds the logo (ADR-0246).
        let held = self.loader_layout().map(|layout| layout.logo_place());
        let start = if from == ScreenKind::Menu {
            menu_logo(self)
        } else {
            held.or(Some(corner))
        };
        let navigated = match board {
            Some(ms) => {
                let length = self
                    .theme
                    .transition_ns(Theme::ns(ms * slam_ui::choreography::STORYBOARD_TIME_SCALE));
                let navigated = self.stack.navigate_choreographed(nav, now_ns, length);
                if navigated == Navigated::Stay {
                    self.storyboard_ms = ms;
                }
                navigated
            }
            None => self.stack.navigate(nav, now_ns),
        };
        // The builder and the layouts open from the settings: closed, they give the panel
        // back where it was.
        if navigated == Navigated::Stay
            && from_settings
            && std::mem::take(&mut self.back_to_settings)
        {
            self.open_settings(now_ns);
        }
        // A logo still flying turns back from where it is (ADR-0236).
        let in_flight = self
            .logo_flight
            .filter(|f| !f.is_done(now_ns))
            .map(|f| f.place(now_ns));
        // The menu's share of the logo goes on from where it is too.
        let share = match (self.logo_flight, in_flight) {
            (Some(flight), Some(_)) => flight.menu_share(now_ns),
            _ => f32::from(u8::from(from == ScreenKind::Menu)),
        };
        let start = in_flight.or(start);
        // Where a flight out of the corner starts: the corner, or where the logo is.
        let from_corner = in_flight.unwrap_or(corner);
        // A flight turned back sets off at once, without the storyboard's wait.
        let wait = |ms: f32| if in_flight.is_some() { 0.0 } else { ms };
        if navigated != Navigated::Stay {
            return navigated;
        }
        self.logo_flight = None;
        let back_to_corner = from == ScreenKind::Loader && to == ScreenKind::SongSelect;
        if (board.is_none() && !back_to_corner)
            || self.theme.animations != slam_ui::theme::Animations::Full
        {
            return navigated;
        }
        let at = |ms: f32| {
            self.theme
                .transition_ns(Theme::ns(ms * slam_ui::choreography::STORYBOARD_TIME_SCALE))
        };
        let [width, height] = self.size;
        let flight = match (from, to, start) {
            // The logo shrinks into the corner while the buttons fly off
            // (`storyboard-menu.png`, 90 to 450 ms).
            (ScreenKind::Menu, ScreenKind::SongSelect, Some(from)) => Some(LogoFlight::new(
                from,
                corner,
                now_ns + at(wait(90.0)),
                0,
                at(360.0),
            )),
            (ScreenKind::SongSelect, ScreenKind::Menu, _) => menu_logo(self).map(|to| {
                LogoFlight::new(
                    from_corner,
                    to,
                    now_ns,
                    0,
                    at(slam_ui::choreography::SONG_SELECT_TO_MENU_MS * 0.8),
                )
            }),
            // Pressed, the logo pulses, then rises out of the corner and shrinks to its
            // place over the card, or small in the middle without the screen
            // (`storyboard-play.png`, `storyboard-direct.png`); the screen holds it there.
            (ScreenKind::SongSelect, ScreenKind::Loader | ScreenKind::Play, _) => {
                let target = self.loader_layout().map_or(
                    LogoPlace {
                        centre: [width / 2.0, height / 2.0],
                        size: corner.size * 0.5,
                        opacity: 0.0,
                    },
                    |layout| layout.logo_place(),
                );
                Some(LogoFlight::new(
                    from_corner,
                    target,
                    now_ns,
                    at(wait(100.0)),
                    at(350.0),
                ))
            }
            // Out of a play or its results the logo comes in from beyond its corner, once the
            // list has begun to gather (ADR-0260).
            (ScreenKind::Play | ScreenKind::Results, ScreenKind::SongSelect, _) => {
                let beyond = LogoPlace {
                    centre: [
                        corner.centre[0] + corner.size * 0.45,
                        corner.centre[1] + corner.size * 0.45,
                    ],
                    size: corner.size * 0.6,
                    opacity: 0.0,
                };
                Some(LogoFlight::new(
                    in_flight.unwrap_or(beyond),
                    corner,
                    now_ns + at(wait(120.0)),
                    0,
                    at(520.0),
                ))
            }
            // Back from the screen before play: the logo flies home to the corner.
            (ScreenKind::Loader, ScreenKind::SongSelect, _) => Some(LogoFlight::new(
                in_flight.or(held).unwrap_or(corner),
                corner,
                now_ns,
                0,
                at(350.0),
            )),
            _ => None,
        };
        let lands = f32::from(u8::from(to == ScreenKind::Menu));
        self.logo_flight = flight.map(|flight| flight.with_menu_share(share, lands));
        navigated
    }

    /// The kind of the screen under the top one.
    fn below_top_kind(&self) -> ScreenKind {
        self.stack
            .below_top()
            .map_or(ScreenKind::Other, ScreenKind::of)
    }

    /// The play screen goes: the results of a passed play take its place, else the song
    /// select is back. Navigation.
    pub fn leave_play(&mut self, now_ns: u64, results: Option<ResultsData>) {
        if self.playing() {
            // Navigation: the data nobody else holds goes now.
            self.held_results.retain(|data| Arc::strong_count(data) > 1);
            self.navigate_screens(after_play(results), now_ns);
            let pending = self.pending_detail.take();
            if let AppScreen::Results(results) = self.stack.top() {
                let id = results.data().id;
                self.remember_results_map(id);
            }
            if let AppScreen::Results(results) = self.stack.top_mut() {
                results.start(now_ns);
                if let Some((id, detail)) = pending
                    && id == results.data().id
                {
                    results.set_detail(detail, now_ns);
                }
                self.held_results.push(results.share());
            }
        }
    }

    pub(super) fn set_loading(&mut self, loading: bool) {
        self.loading = loading;
        self.song_select.set_status(if loading {
            SongSelectStatus::Loading
        } else {
            self.library_status
        });
    }
}

pub(super) fn play_over(state: PlayState) -> bool {
    matches!(state, PlayState::Results | PlayState::Exited)
}

/// How far a storyboard between the main menu and the song select is towards the song
/// select, 0 to 1, from the visible layers given as (is the menu, is the song select, its
/// stage); `None` when no such storyboard runs.
pub(super) fn menu_song_progress(layers: impl Iterator<Item = (bool, bool, Stage)>) -> Option<f32> {
    let mut menu = false;
    let mut song = None;
    for (is_menu, is_song, stage) in layers {
        menu |= is_menu;
        if is_song {
            song = match stage {
                Stage::Enter { t, back: false } => Some(t),
                Stage::Leave { t, back: true } => Some(1.0 - t),
                _ => None,
            };
        }
    }
    song.filter(|_| menu)
}

/// Whether `screen` moves its own parts in a storyboarded transition (ADR-0210); the others
/// only fade.
pub(super) fn choreographs(screen: &AppScreen) -> bool {
    matches!(
        screen,
        AppScreen::Menu(_)
            | AppScreen::SongSelect
            | AppScreen::Results(_)
            | AppScreen::HudLayouts(_)
            | AppScreen::HudEditor(_)
            | AppScreen::SkinBuilder(_)
    )
}

/// How visible a screen without a storyboard part is at `stage` of a storyboard
/// `storyboard_ms` long: it goes in the first [`UNCHOREOGRAPHED_FADE_MS`] and comes in the
/// last ones, so the storyboarded screen has the middle to itself.
pub(super) fn unchoreographed_fade(stage: Stage, storyboard_ms: f32) -> f32 {
    use slam_ui::choreography::part;
    let fade = UNCHOREOGRAPHED_FADE_MS.min(storyboard_ms);
    match stage.storyboard_ms(storyboard_ms) {
        None => 1.0,
        Some(ms) if matches!(stage, Stage::Leave { .. }) => 1.0 - part(ms, 0.0, fade),
        Some(ms) => part(ms, storyboard_ms - fade, fade),
    }
}

/// Which screen a navigation goes to, for choosing its storyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ScreenKind {
    Menu,
    SongSelect,
    Loader,
    Play,
    Results,
    HudLayouts,
    HudEditor,
    Other,
}

impl ScreenKind {
    pub(super) fn of(screen: &AppScreen) -> ScreenKind {
        match screen {
            AppScreen::Menu(_) => ScreenKind::Menu,
            AppScreen::SongSelect => ScreenKind::SongSelect,
            AppScreen::Loader(_) => ScreenKind::Loader,
            AppScreen::Play(_) => ScreenKind::Play,
            AppScreen::Results(_) => ScreenKind::Results,
            AppScreen::HudLayouts(_) => ScreenKind::HudLayouts,
            AppScreen::HudEditor(_) => ScreenKind::HudEditor,
            // It comes in as the layouts screen does.
            AppScreen::SkinBuilder(_) => ScreenKind::HudLayouts,
        }
    }
}

/// The storyboard of going from `from` to `to`, in its own ms at speed 1; `None` for the
/// plain transition (ADR-0210, `docs/design/mockups/storyboard-*.png`).
pub(super) fn storyboard(from: ScreenKind, to: ScreenKind) -> Option<f32> {
    use ScreenKind::*;
    use slam_ui::choreography::{
        EDITOR_IN_MS, EDITOR_OUT_MS, LAYOUTS_IN_MS, LAYOUTS_OUT_MS, MENU_TO_SONG_SELECT_MS,
        PLAY_AWAY_MS, PLAY_TO_RESULTS_MS, RESULTS_AWAY_MS, SONG_SELECT_TO_MENU_MS,
        SONG_SELECT_TO_PLAY_MS, SONG_SELECT_TO_RESULTS_MS,
    };
    match (from, to) {
        (Menu, SongSelect) => Some(MENU_TO_SONG_SELECT_MS),
        (SongSelect, Menu) => Some(SONG_SELECT_TO_MENU_MS),
        (SongSelect, Loader | Play) => Some(SONG_SELECT_TO_PLAY_MS),
        (Play, Results) => Some(PLAY_TO_RESULTS_MS),
        // A local score opens and closes with the results' own storyboard (ADR-0249).
        (SongSelect, Results) => Some(SONG_SELECT_TO_RESULTS_MS),
        (Results, SongSelect | Loader | Play) => Some(RESULTS_AWAY_MS),
        // The player left the play: it goes to black, the song select comes in after.
        (Play, SongSelect) => Some(PLAY_AWAY_MS),
        // The layouts come over whatever they were opened from (ADR-0252).
        (_, HudEditor) => Some(EDITOR_IN_MS),
        (HudEditor, _) => Some(EDITOR_OUT_MS),
        (_, HudLayouts) => Some(LAYOUTS_IN_MS),
        (HudLayouts, _) => Some(LAYOUTS_OUT_MS),
        _ => None,
    }
}

pub(super) fn after_play(results: Option<ResultsData>) -> Nav<AppScreen> {
    match results {
        Some(data) => Nav::Replace(AppScreen::Results(Results::new(data))),
        None => Nav::Pop,
    }
}
