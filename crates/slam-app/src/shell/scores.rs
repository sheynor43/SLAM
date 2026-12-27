//! Local scores and results: opening them, their details and the miss previews.

use super::*;

impl ShellState {
    /// "artist - title [difficulty]" of a difficulty of the song select's list.
    pub(super) fn beatmap_title(&self, set: usize, difficulty: usize) -> String {
        let row = self.song_select.list().sets.get(set);
        match (row, row.and_then(|r| r.difficulties.get(difficulty))) {
            (Some(row), Some(d)) => results::title(&row.artist, &row.title, &d.version),
            _ => String::new(),
        }
    }

    /// The results of the saved score `row` of the selected difficulty, over the song select.
    /// Back returns to it; Retry plays that difficulty, as the results of a play do. Navigation.
    pub(super) fn open_score(&mut self, row: &ScoreRow, now_ns: u64) -> Option<Nav<AppScreen>> {
        let (set, difficulty) = self.song_select.selected()?;
        let file = self.file(set, difficulty)?.clone();
        let localizer = self.localizer.clone()?;
        self.last_file = Some(file);
        self.last_title = self.beatmap_title(set, difficulty);
        self.last_info = self.play_info(set, difficulty);
        // Ids of viewed scores count down from the top: plays count up from zero.
        self.viewed_id = self.viewed_id.wrapping_sub(1);
        let data = results::score_data(
            self.viewed_id,
            self.last_title.clone(),
            row,
            &self.last_info,
            &crate::local_time::text_at(row.date_ms.div_euclid(1000)),
            &localizer,
        );
        let mut screen = Results::new(data);
        screen.start(now_ns);
        screen.view_saved();
        self.remember_results_map(self.viewed_id);
        self.request_score_detail(self.viewed_id, row, set, difficulty);
        self.held_results.retain(|data| Arc::strong_count(data) > 1);
        self.held_results.push(screen.share());
        Some(Nav::Push(AppScreen::Results(screen)))
    }

    /// Shows the replay file of the listed score `row` in the file manager: a thread reads
    /// the beatmap and its scores for the file's name.
    pub(super) fn show_score_replay(&mut self, row: &ScoreRow) {
        let Some(dirs) = Dirs::detect() else {
            return;
        };
        let Some(map) = self
            .song_select
            .selected()
            .and_then(|(set, difficulty)| self.file(set, difficulty).cloned())
        else {
            return;
        };
        let (scores, replays, profile) = (dirs.scores(), dirs.replays(), self.rules);
        let (date, total) = (
            row.date_ms,
            i64::try_from(row.total_score).unwrap_or(i64::MAX),
        );
        let started = std::thread::Builder::new()
            .name("slam-reveal-score".to_owned())
            .spawn(
                move || match crate::scores::replay_of(&scores, &map, profile, date, total) {
                    Some(name) => crate::reveal::reveal(replays.join(name)),
                    None => tracing::warn!("scores: the score's replay is not known any more"),
                },
            );
        if let Err(e) = started {
            tracing::warn!("scores: cannot start the thread: {e}");
        }
    }

    /// Asks for the results detail of the saved score `row` of `set`, `difficulty`
    /// (ADR-0248): a thread reads its record and the beatmap and sends it back.
    fn request_score_detail(&mut self, id: u64, row: &ScoreRow, set: usize, difficulty: usize) {
        let Some(dirs) = Dirs::detect() else {
            return;
        };
        let Some(map) = self.file(set, difficulty).cloned() else {
            return;
        };
        let request = crate::results_detail::ScoreRequest {
            id,
            scores: dirs.scores(),
            replays: Some(dirs.replays()),
            profile: self.rules,
            date_ms: row.date_ms,
            total_score: i64::try_from(row.total_score).unwrap_or(i64::MAX),
            map,
        };
        crate::results_detail::spawn_for_score(request, self.details_tx.clone());
    }

    /// Keeps the beatmap of the results `id` (the last one asked for) for its miss
    /// previews (ADR-0249). Navigation.
    pub(super) fn remember_results_map(&mut self, id: u64) {
        let Some(map) = self.last_file.clone() else {
            return;
        };
        if self.results_maps.len() >= 8 {
            self.results_maps.remove(0);
        }
        self.results_maps.push((id, map));
    }

    /// Where the loader sends the miss browser's previews (ADR-0249).
    pub fn previews_sender(&self) -> std::sync::mpsc::Sender<crate::miss_preview::PreviewMessage> {
        self.previews_tx.clone()
    }

    /// Follows the miss the open browser shows (ADR-0249): asks for its preview when it
    /// changes, or lets the saved cursor play when its play has no replay to play again.
    pub fn want_preview(&mut self, now_ns: u64) {
        let AppScreen::Results(results) = self.stack.top_mut() else {
            self.preview_asked = None;
            self.preview_request = None;
            return;
        };
        let Some(browser) = results.browser() else {
            self.preview_asked = None;
            self.preview_request = None;
            return;
        };
        let id = results.data().id;
        let selected = browser.selected;
        if self
            .preview_asked
            .is_some_and(|(_, of, miss)| of == id && miss == selected)
        {
            return;
        }
        let Some(miss) = results.detail().and_then(|d| d.misses.get(selected)) else {
            return;
        };
        let miss_ms = miss.target_ms;
        let cursor = slam_ui::results::preview::PreviewSource::Cursor {
            span: match (miss.trajectory.first(), miss.trajectory.last()) {
                (Some(a), Some(b)) => [a.time - miss_ms, b.time - miss_ms],
                _ => [0.0, 0.0],
            },
        };
        let mods: Vec<String> = results
            .data()
            .mods
            .iter()
            .map(|m| m.as_str().to_owned())
            .collect();
        // A practiced attempt's replay begins where practice started it.
        let practice = self
            .results_practice
            .iter()
            .find(|(of, ..)| *of == id)
            .map(|(_, path, from)| (path.clone(), *from));
        let replay = self
            .results_replays
            .iter()
            .find(|(of, _)| *of == id)
            .map(|(_, path)| path.clone())
            .or_else(|| practice.as_ref().map(|(path, _)| path.clone()));
        let practice_from = practice.and_then(|(_, from)| from);
        let map = self
            .results_maps
            .iter()
            .find(|(of, _)| *of == id)
            .map(|(_, path)| path.clone());
        let autoplay = mods.iter().any(|m| m == "AT" || m == "CN");
        match map.filter(|_| replay.is_some() || autoplay) {
            Some(map) => {
                self.preview_next += 1;
                self.preview_asked = Some((self.preview_next, id, selected));
                self.preview_request = Some(crate::miss_preview::PreviewRequest {
                    id: self.preview_next,
                    map,
                    replay,
                    practice_from,
                    mods,
                    profile: self.rules,
                    miss_ms,
                });
                results
                    .set_preview_source(slam_ui::results::preview::PreviewSource::Loading, now_ns);
            }
            None => {
                self.preview_asked = Some((0, id, selected));
                self.preview_request = None;
                results.set_preview_source(cursor, now_ns);
            }
        }
    }

    /// The preview request to send, if any.
    pub fn take_preview_request(&mut self) -> Option<crate::miss_preview::PreviewRequest> {
        self.preview_request.take()
    }

    /// Puts back a request the loader had no room for: sent on the next tick.
    pub fn return_preview_request(&mut self, request: crate::miss_preview::PreviewRequest) {
        if self.preview_asked.is_some_and(|(id, ..)| id == request.id) {
            self.preview_request = Some(request);
        }
    }

    /// The next preview the loader sent, if any.
    pub fn poll_preview(&mut self) -> Option<crate::miss_preview::PreviewMessage> {
        self.previews_rx.try_recv().ok()
    }

    /// Whether preview `id` is the one the browser waits for.
    pub fn preview_wanted(&self, id: u64) -> bool {
        id != 0 && self.preview_asked.is_some_and(|(asked, ..)| asked == id)
    }

    /// Preview `id`, covering `span` (ms from the miss), went to the draw thread: the
    /// browser shows it.
    pub fn preview_ready(&mut self, id: u64, span: [f64; 2], now_ns: u64) {
        if self.preview_wanted(id)
            && let AppScreen::Results(results) = self.stack.top_mut()
        {
            results.set_preview_source(
                slam_ui::results::preview::PreviewSource::Ready { id, span },
                now_ns,
            );
        }
    }

    /// Preview `id` could not be made: the saved cursor plays instead.
    pub fn preview_failed(&mut self, id: u64, now_ns: u64) {
        if !self.preview_wanted(id) {
            return;
        }
        let AppScreen::Results(results) = self.stack.top_mut() else {
            return;
        };
        let Some(browser) = results.browser() else {
            return;
        };
        let Some(miss) = results
            .detail()
            .and_then(|d| d.misses.get(browser.selected))
        else {
            return;
        };
        let span = match (miss.trajectory.first(), miss.trajectory.last()) {
            (Some(a), Some(b)) => [a.time - miss.target_ms, b.time - miss.target_ms],
            _ => [0.0, 0.0],
        };
        results.set_preview_source(
            slam_ui::results::preview::PreviewSource::Cursor { span },
            now_ns,
        );
    }

    /// Where the loader sends the results details of passed plays (ADR-0248).
    pub fn details_sender(&self) -> std::sync::mpsc::Sender<crate::results_detail::DetailMessage> {
        self.details_tx.clone()
    }

    /// Takes the results details built off the update thread (ADR-0248): a screen showing
    /// their play gets its own; a play's that comes before its screen waits for it.
    pub fn take_results_details(&mut self, now_ns: u64) {
        while let Ok(message) = self.details_rx.try_recv() {
            let crate::results_detail::DetailMessage {
                id,
                detail,
                replay,
                practice,
            } = message;
            if let Some(path) = replay {
                if self.results_replays.len() >= 8 {
                    self.results_replays.remove(0);
                }
                self.results_replays.push((id, path));
            }
            if let Some((path, from)) = practice {
                if self.results_practice.len() >= 8 {
                    self.results_practice.remove(0);
                }
                self.results_practice.push((id, path, from));
            }
            let mut shown = false;
            for screen in self.stack.iter_mut() {
                if let AppScreen::Results(results) = screen
                    && results.data().id == id
                {
                    results.set_detail(Arc::clone(&detail), now_ns);
                    shown = true;
                }
            }
            if !shown {
                self.pending_detail = Some((id, detail));
            }
        }
    }

    /// The mapper and the star rating of a difficulty of the song select's list.
    pub(super) fn play_info(&self, set: usize, difficulty: usize) -> results::PlayInfo {
        let row = self.song_select.list().sets.get(set);
        let diff = row.and_then(|r| r.difficulties.get(difficulty));
        results::PlayInfo {
            title: row.map(|r| r.title.clone()).unwrap_or_default(),
            artist: row.map(|r| r.artist.clone()).unwrap_or_default(),
            version: diff.map(|d| d.version.clone()).unwrap_or_default(),
            rules: self.rules,
            creator: row.map(|r| r.creator.clone()).unwrap_or_default(),
            stars: diff.and_then(|d| d.stars),
            difficulty: None,
            rate: 1.0,
        }
    }

    /// Shows and records each saved replay, retaining its own file for the history.
    pub fn replay_saved(&mut self, path: PathBuf, now_ns: u64) -> Option<PathBuf> {
        self.show_file_notice(
            slam_ui::toast::REPLAY_SAVED,
            None,
            path.clone(),
            false,
            now_ns,
        );
        self.toast_path.replace(path)
    }

    /// Lays the results screen out for the window and the skin's look.
    pub(super) fn lay_out_results(&mut self) {
        let [width, height] = self.size;
        self.results_layout =
            ResultsLayout::new_for(width, height, &self.theme, self.ranking_art.as_ref());
        // The player's own layout of stable's components moves Retry (ADR-0303).
        if let (Some(section), None) = (&self.results_layouts.active, &self.results_layout.board)
            && slam_ui::results::legacy::is_stable_section(section)
        {
            use slam_ui::results::legacy::{Blocks, Legacy, LegacyLayout};
            let mut blocks = Blocks::default();
            blocks.add(Legacy::Retry, self.results_layout.buttons[0]);
            let unit = slam_ui::results::stable::Metrics::new(width, height).ui(1.0);
            let legacy = LegacyLayout::new(section, false, width, height, unit, &blocks.0);
            self.results_layout.buttons[0] = legacy
                .placed(Legacy::Retry)
                .map_or_else(Default::default, |p| p.rect(self.results_layout.buttons[0]));
        }
        // The player's own layout places the parts its way (ADR-0301).
        if let (Some(section), Some(_)) = (&self.results_layouts.active, &self.results_layout.board)
            && !slam_ui::results::legacy::is_stable_section(section)
        {
            self.results_layout.board = Some(slam_ui::results::parts::BoardLayout::from_section(
                section,
                width,
                height,
                &self.theme,
            ));
        }
    }

    /// Turns the old setting's choice into what it showed once a skin is loaded
    /// (ADR-0301), and saves it. Nothing else changes.
    pub(super) fn settle_results_choice(&mut self, ranking: &crate::ranking_skin::RankingSkin) {
        let choice = self.settings.results.choice();
        if choice != slam_ui::results::choice::ResultsChoice::FromStyle || !ranking.loaded {
            return;
        }
        let settled = choice.settled(ranking.present).id();
        for settings in std::iter::once(&mut self.settings).chain(self.editing.as_mut()) {
            if settings.results.layout == choice.id() {
                settings.results.layout = settled.to_owned();
            }
        }
        self.save_request = Some(Box::new(self.settings.clone()));
    }
}
