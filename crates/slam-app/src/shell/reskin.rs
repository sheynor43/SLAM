//! Another skin during a play (ADR-0096): asked for, loaded and put on.

use super::*;

/// The play prepared again with changed settings, to take its scene and samples (ADR-0096).
pub(super) enum Reskin {
    Idle,
    /// Asked of the loader as this request, with these options, for the play of this id.
    Preparing(u64, PlayOptions, u64),
    /// Ready for the play of this id, waiting for it to show its pause or fail menu.
    Ready(Box<Prepared>, PlayOptions, u64),
}

/// A quit play whose voices the mixer silences. The session keeps its samples until the
/// mixer has handed all of theirs back, so that the update thread never drops the last
/// reference to one.
pub(super) struct Retiring {
    pub(super) session: Box<PlaySession>,
    pub(super) beatmap: Arc<ReplayBeatmap>,
    /// Since when the mixer has had no voice.
    pub(super) idle_since: Option<u64>,
}

impl Retiring {
    /// What the loader takes to free the session.
    pub(super) fn into_trash(self) -> Trash {
        Trash::Session(self.session, self.beatmap)
    }
}

impl PlayHost {
    /// Asks the loader for the running play again when the settings panel closed with
    /// changes to what it was prepared with (ADR-0096). Allocates, on that event only.
    pub(super) fn ask_reskin(&mut self, state: &mut ShellState) {
        // Kept until a play is on: one still loading may have read the skin before it
        // changed on disk (ADR-0200), and compares what it was prepared with once it starts.
        if !state.settings_changed {
            return;
        }
        let Some(game) = &self.game else {
            return;
        };
        state.settings_changed = false;
        let (Some(map), Some(loaded_with)) = (&game.map, &game.options) else {
            return;
        };
        if game.ending != Ending::Playing {
            return;
        }
        let options = PlayOptions {
            mods: loaded_with.mods.clone(),
            // Another profile is for the next play: this one goes on by its rules.
            rules: loaded_with.rules,
            ..state.play_options()
        };
        if options == *loaded_with {
            // Back to the play's own look: what was coming or waiting is not wanted. A
            // result still coming finds no request and is freed.
            if let Reskin::Ready(prepared, ..) = std::mem::replace(&mut self.reskin, Reskin::Idle) {
                self.loader.free(Trash::Prepared(prepared));
            }
            return;
        }
        if let Reskin::Preparing(_, wanted, _) | Reskin::Ready(_, wanted, _) = &self.reskin
            && options == *wanted
        {
            return;
        }
        self.next_request += 1;
        if !self.loader.request(
            self.next_request,
            map.clone(),
            options.clone(),
            self.audio.sample_rate,
        ) {
            // The loader's queue is full: asked again on the next tick.
            state.settings_changed = true;
        } else {
            // A newer look wins over one still coming or waiting.
            let id = game.id;
            if let Reskin::Ready(prepared, ..) = std::mem::replace(
                &mut self.reskin,
                Reskin::Preparing(self.next_request, options, id),
            ) {
                self.loader.free(Trash::Prepared(prepared));
            }
        }
    }

    /// Keeps the play prepared again, for [`PlayHost::apply_reskin`].
    pub(super) fn take_reskin(&mut self, loaded: crate::loader::LoadResult) {
        let Reskin::Preparing(_, options, id) = std::mem::replace(&mut self.reskin, Reskin::Idle)
        else {
            return;
        };
        match loaded.result {
            // The same beatmap only: a file changed on disk would not match the session's
            // objects.
            Ok(prepared)
                if self
                    .game
                    .as_ref()
                    .is_some_and(|g| g.id == id && g.beatmap.hash == prepared.beatmap_hash) =>
            {
                self.reskin = Reskin::Ready(prepared, options, id);
            }
            Ok(prepared) => self.loader.free(Trash::Prepared(prepared)),
            // The loader logged it; the play keeps its look.
            Err(message) => self.loader.free(Trash::Message(message)),
        }
    }

    /// Gives the running play the scene and samples prepared again, at once or once it
    /// shows its pause or fail menu by `skin.apply_in_play` (ADR-0096, ADR-0202); the rest
    /// goes back to the loader to free. Allocates as the scene goes to the draw thread, on
    /// that event only.
    pub(super) fn apply_reskin(&mut self) {
        let stale = matches!(&self.reskin, Reskin::Ready(_, _, id)
            if self.game.as_ref().is_none_or(|g| g.id != *id));
        // In the middle of the play only with `skin.apply_in_play = now` (ADR-0202), and not
        // for a play on its way out.
        let now = self.menu_shown()
            || (self.reskin_now
                && self
                    .game
                    .as_ref()
                    .is_some_and(|g| g.ending == Ending::Playing));
        // The scene and the samples change together: without room for the scene, neither
        // does until the draw thread takes the last one.
        if !matches!(self.reskin, Reskin::Ready(..))
            || (!stale && (!now || self.scenes.slots() == 0))
        {
            return;
        }
        let Reskin::Ready(prepared, options, id) =
            std::mem::replace(&mut self.reskin, Reskin::Idle)
        else {
            return;
        };
        let Some(game) = self.game.as_mut().filter(|g| g.id == id) else {
            self.loader.free(Trash::Prepared(prepared));
            return;
        };
        let Prepared {
            beatmap,
            mods,
            audio,
            mut sounds,
            mut scene,
            background_name,
            beatmap_hash,
            beatmap_bytes,
            live_pp,
            ..
        } = *prepared;
        // A calculator that runs already has the play's judgements.
        let mut live_pp = live_pp;
        if !game.session.has_live_pp() {
            game.session.set_live_pp(live_pp.take());
        }
        // A full mixer queue leaves a looping voice to the next update's retried stops.
        let _ = game
            .session
            .replace_samples(&mut sounds, &mut self.audio.mixer);
        // The play goes on behind the new look: its background stays at its dim instead of
        // fading in from white again (ADR-0202). The looping voices stopped here start again
        // on the next update with the new samples, as the rules keep them alive.
        scene.settle_background();
        scene.settle_hud();
        game.stable_pause = scene.stable_pause_sizes();
        style_menu(&mut game.session, self.pause_menu, game.stable_pause);
        let (skip_element, skip_size) = scene.skip_button();
        game.session.set_skip_button(skip_element, skip_size);
        game.session.set_menu_placement(scene.menu_placement());
        game.session.set_skip_style(scene.skip_style());
        game.session.set_service_options(scene.service_options());
        game.session.set_hold_ns(self.hold_ns);
        if let Err(rtrb::PushError::Full((_, scene))) = self.scenes.push((game.id, scene)) {
            // Room was checked above; the update thread is the only producer.
            self.loader.free(Trash::Other(Box::new(scene)));
        }
        game.options = Some(options);
        self.loader.free(Trash::Other(Box::new((
            beatmap,
            mods,
            audio,
            sounds,
            background_name,
            beatmap_hash,
            beatmap_bytes,
            live_pp,
        ))));
    }
}
