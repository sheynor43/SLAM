//! The host's side of an output that goes and comes (ADR-0089, ADR-0318, ADR-0319): a switch
//! from the settings, a loss, and an output the output thread opened by itself.

use super::host::Audio;
use super::*;

impl PlayHost {
    /// Takes the output the output thread opened, once no play, play's preparation or
    /// play's track waits on the old one (ADR-0089; the preparation's samples are at the old
    /// output's rate, ADR-0102); one that replaces a lost output goes to the play on. The old
    /// handles go to the output thread to be freed: their player joins its decoder. Allocates
    /// only then.
    pub(super) fn switch_output(&mut self, now_ns: u64, state: &mut ShellState) {
        let busy = self.game.is_some() || !matches!(self.pending, Pending::Idle);
        let rate = busy.then_some(self.audio.sample_rate);
        let Some(link) = &mut self.output else {
            return;
        };
        if let Some(old) = self.retired.take()
            && let Err(Request::Retire(old)) = link.request(Request::Retire(old))
        {
            self.retired = Some(old);
        }
        // Before anything else is asked: what opens next depends on it.
        if rate != self.playing_rate && link.request(Request::Playing(rate)).is_ok() {
            self.playing_rate = rate;
        }
        if self.retired.is_some() {
            return;
        }
        if let Some(new) = self.arriving.take() {
            self.arrive(new, state);
            return;
        }
        if self.switching
            && (self.game.is_some()
                || matches!(self.pending, Pending::Preparing(_) | Pending::Track { .. }))
        {
            return;
        }
        let new = match link.opened() {
            None => return,
            Some(output::Opened::Recovered(new)) => {
                if self.switching {
                    // Closed since, for the one the settings asked for.
                    self.retired = Some(new);
                    return;
                }
                // Prepared for the output that has just closed.
                self.cancel_pending(now_ns, state);
                self.tell_of(&new, state);
                if self.game.is_some() {
                    self.no_output = true;
                    self.arriving = Some(new);
                    return;
                }
                new
            }
            Some(output::Opened::Gone(reason)) => {
                // The settings have asked for another since: its answer follows.
                if !self.switching {
                    self.leave_music();
                    self.no_output = true;
                    self.cancel_pending(now_ns, state);
                    tell(&mut self.told, state, AudioTrouble::NotOpened, reason);
                }
                return;
            }
            Some(output::Opened::Lost(reason)) => {
                self.switching = false;
                self.no_output = true;
                tell(&mut self.told, state, AudioTrouble::NotOpened, reason);
                return;
            }
            Some(output::Opened::Asked(new)) => {
                self.tell_of(&new, state);
                new
            }
            Some(output::Opened::Previous(new, reason)) => {
                tell(&mut self.told, state, AudioTrouble::Previous, reason);
                new
            }
        };
        self.switching = false;
        self.take_output(new);
    }

    /// Calls off a play on its way.
    fn cancel_pending(&mut self, now_ns: u64, state: &mut ShellState) {
        if !matches!(self.pending, Pending::Idle) {
            self.free_pending();
            state.finish_loading(now_ns, None);
        }
    }

    /// Tells the output thread of an output picked in the settings over a play that has none
    /// (ADR-0319): it opens at the play's rate. Allocates then.
    pub(super) fn want_output(&mut self, settings: &crate::settings::Audio) {
        let asked = self.retry_output || output::output_changed(settings, &self.requested);
        if self.game.is_none() || !self.no_output || !asked {
            return;
        }
        if let Some(link) = &mut self.output
            && link
                .request(Request::Want(Box::new(settings.clone())))
                .is_ok()
        {
            self.requested.clone_from(settings);
            self.retry_output = false;
        }
    }

    /// Tells of a device that plays in place of the chosen one; any other output that opens
    /// as it should makes the next trouble news again.
    fn tell_of(&mut self, new: &Audio, state: &mut ShellState) {
        if new.substitute {
            tell(
                &mut self.told,
                state,
                AudioTrouble::Substitute,
                output::Reason::NotFound,
            );
        } else {
            self.told = None;
        }
    }

    /// Hands `new` to the play that lost its output, once it has a position: until then the
    /// play's clock has nothing to go by. Allocates the track's path.
    fn arrive(&mut self, mut new: Box<Audio>, state: &ShellState) {
        match &self.game {
            // The settings have asked for another since.
            _ if self.switching => self.retired = Some(new),
            // It died on the way: the output thread sends the next one.
            _ if new.counters.failed.load(Ordering::Relaxed) => self.retired = Some(new),
            None => self.take_output(new),
            // It goes with the next tick.
            Some(game) if game.ending != Ending::Playing => self.arriving = Some(new),
            Some(_) if new.sample_rate != self.audio.sample_rate => {
                // The play started as the output changed by itself: its samples are at the old
                // rate. The output thread knows of the play by now.
                let asked = self
                    .output
                    .as_mut()
                    .is_some_and(|link| link.request(Request::Again).is_ok());
                if asked {
                    self.retired = Some(new);
                } else {
                    self.arriving = Some(new);
                }
            }
            Some(_) if new.output.read().is_none() => self.arriving = Some(new),
            Some(_) => {
                if let Some(track) = &self.track {
                    // A fresh queue takes it.
                    let _ = new.player.load(TrackSource::File(track.clone()));
                }
                self.replace_audio(new);
                // The new device's own offset (ADR-0231).
                let timing = &state.live_settings().timing;
                let offset = timing.effective_offset(&self.audio.device.key);
                if let Some(game) = &mut self.game {
                    game.session.change_output(&self.audio.player, offset);
                }
            }
        }
    }

    /// Takes `new` with no play on: the track plays on from where the old output left it,
    /// with its rate.
    fn take_output(&mut self, mut new: Box<Audio>) {
        let music = self
            .audio
            .music
            .read()
            .filter(|m| m.generation == self.audio.player.generation());
        let resume = output::resume_point(self.audio.output.read(), music, new.sample_rate);
        if let (Some(track), Some((frame, playing))) = (&self.track, resume) {
            let player = &mut new.player;
            // A fresh queue takes these; a failure leaves the track stopped.
            let _ = player.set_rate(self.audio.player.rate());
            let _ = player
                .load(TrackSource::File(track.clone()))
                .and_then(|_| player.seek(frame));
            if playing {
                let _ = player.play();
            }
        }
        self.replace_audio(new);
    }

    /// Puts `new` in place of the handles, which go to the output thread; the menu music goes
    /// on in its decks.
    fn replace_audio(&mut self, mut new: Box<Audio>) {
        self.leave_music();
        self.no_output = false;
        self.retry_output = false;
        std::mem::swap(&mut self.audio, &mut new);
        // The new preview decks play at the speed of a new player.
        self.preview_speed = None;
        // Voice ids count anew in the new mixer.
        self.intro_voices = [VoiceId::NONE; 2];
        let left = self.music_left.take();
        let at = left.and_then(|(ms, track)| (track == self.menu_music.track_id()).then_some(ms));
        self.menu_music.move_to(at, &mut self.audio.previews);
        if let Some(link) = &mut self.output
            && let Err(Request::Retire(old)) = link.request(Request::Retire(new))
        {
            self.retired = Some(old);
        }
    }

    /// Remembers where the menu music was last heard, for the next output: the first call
    /// since the last one counts.
    pub(super) fn leave_music(&mut self) {
        if self.music_left.is_none() {
            self.music_left = Some((self.player_ms, self.menu_music.track_id()));
        }
    }

    /// Notices an output that failed while open (a device unplugged or taken away), and the
    /// settings closing without one, which asks for it once more (ADR-0318). One relaxed
    /// load a tick; allocates only when there is something to tell.
    pub(super) fn watch_output(&mut self, now_ns: u64, state: &mut ShellState) {
        if state.take_settings_closed() && self.no_output && !self.switching {
            self.retry_output = true;
        }
        if !self.switching && !self.no_output && self.audio.counters.failed.load(Ordering::Relaxed)
        {
            tracing::warn!("audio: the output failed; no sound until another opens");
            self.leave_music();
            self.no_output = true;
            tell(
                &mut self.told,
                state,
                AudioTrouble::Lost,
                output::Reason::Other,
            );
            // A play on its way would start on a clock that stands still.
            self.cancel_pending(now_ns, state);
        }
    }
}

/// Tells the player of `trouble`, unless that was the last thing `told`.
fn tell(
    told: &mut Option<(AudioTrouble, output::Reason)>,
    state: &mut ShellState,
    trouble: AudioTrouble,
    reason: output::Reason,
) {
    if *told != Some((trouble, reason)) {
        *told = Some((trouble, reason));
        state.note_audio_trouble(trouble, reason);
    }
}

#[cfg(test)]
mod tests;
