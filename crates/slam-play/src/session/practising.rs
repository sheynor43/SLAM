//! Practice inside a play (ADR-0262): seeks, the repeated stretch and the speed.

use super::*;

/// Practice from a fail starts this long before it, ms.
pub(super) const PRACTICE_LEAD_MS: f64 = 2_500.0;

impl PlaySession {
    /// Whether the attempt is practice.
    pub fn practised(&self) -> bool {
        self.practised
    }

    /// Whether practice may start in this play (`gameplay.practice`; not in a replay).
    pub fn set_practice_allowed(&mut self, allowed: bool) {
        self.practice_allowed = allowed;
        self.menu.set_practice_allowed(allowed);
        if !allowed && !self.practising() {
            self.practice = None;
        }
    }

    /// Whether practice is under way, and not asked to end.
    pub fn is_practising(&self) -> bool {
        self.practising() && !self.practice_ending
    }

    /// Whether the attempt is practice: the bar was used.
    pub(super) fn practising(&self) -> bool {
        self.practice.as_ref().is_some_and(Practice::is_used)
    }

    /// The practice key goes down or up (`down`): the bar shows while it is held. The attempt
    /// goes on as it is; it becomes practice when the bar is used.
    pub fn hold_practice(&mut self, down: bool, now_ns: u64) {
        let playing = matches!(self.phase, Phase::Playing | Phase::Paused | Phase::Resuming);
        if down && self.practice.is_none() && self.practice_allowed && playing {
            self.practice = Some(Practice::new(self.playable, now_ns));
        }
        if let Some(practice) = &mut self.practice {
            practice.hold(down);
        }
        // Holding Shift for the bar keeps Escape, Space and the retry as they are.
        self.hotkeys.set_shift_free(down && self.practice.is_some());
    }

    /// Puts the bar away; a practice ends with it, and the play starts over as an attempt
    /// that counts. The next tick does it.
    pub fn end_practice(&mut self) {
        self.practice_ending = self.practising();
        if let Some(practice) = &mut self.practice {
            practice.hold(false);
        }
    }

    /// Goes to `time` with the next tick, if the bar is there: from then on the attempt is
    /// practice.
    pub fn seek_practice(&mut self, time: f64) {
        self.begin_practice(time);
        if let Some(practice) = &mut self.practice {
            practice.went(time);
            self.practice_seek = Some(time);
        }
    }

    /// The attempt is practice from here on, if it was not: what was played before is kept
    /// for the offset only.
    fn begin_practice(&mut self, from: f64) {
        if let Some(practice) = &mut self.practice
            && !practice.is_used()
        {
            practice.begin(from);
            self.timed = self.timing();
            self.practised = true;
        }
    }

    /// Practises from `from`, the bar out for a moment. Whether it started.
    pub(super) fn start_practice(&mut self, from: f64, now_ns: u64) -> bool {
        if !self.practice_allowed || self.practising() {
            return false;
        }
        let mut practice = Practice::new(self.playable, now_ns);
        practice.flash(now_ns);
        self.practice = Some(practice);
        self.seek_practice(from);
        true
    }

    /// Gives `event` to the practice, if on. Whether it took it.
    pub(super) fn takes_practice(&mut self, event: &InputEvent) -> bool {
        if !matches!(self.phase, Phase::Playing | Phase::Paused | Phase::Resuming) {
            if let Some(practice) = &mut self.practice {
                practice.let_go();
            }
            return false;
        }
        // The keys that play stay the player's.
        if let InputKind::Key { scancode, .. } | InputKind::KeyRepeat { scancode } = event.kind
            && self.input.bindings().actions_of(Input::Key(scancode)) != Actions::NONE
        {
            return false;
        }
        let size = self.input.layout().window_size();
        // From where the seeks of this tick go already.
        let time = self.practice_seek.unwrap_or(self.last_time);
        let at = self.pointer;
        let Some(practice) = &mut self.practice else {
            return false;
        };
        let used = practice.is_used();
        let (taken, action) = practice.on_event(event, at, size, time);
        if !used && practice.is_used() {
            // A part to repeat was marked.
            practice.went(time);
            self.timed = self.timing();
            self.practised = true;
        }
        match action {
            Some(PracticeAction::Seek(to)) => self.seek_practice(to),
            Some(PracticeAction::Speed(speed)) => {
                self.begin_practice(time);
                self.set_practice_speed(speed);
            }
            Some(PracticeAction::End) => self.end_practice(),
            None => {}
        }
        taken
    }

    /// Plays at `speed` times the mods' rate, the pitch kept; the clock takes it on its next
    /// command.
    pub(super) fn set_practice_speed(&mut self, speed: f64) {
        let own = Speed::of(&self.initial.mods);
        self.speed = Speed {
            rate: own.rate * speed,
            tempo: own.tempo * speed,
            ..own
        };
        self.speed_set = false;
    }

    /// Starts the attempt over at `wanted`, within the beatmap: the rules count the objects before it as gone,
    /// without a judgement. Allocates as [`PlaySession::restart`] does.
    pub(super) fn go_to(&mut self, wanted: f64, sink: &mut impl VoiceSink) {
        let (_, last) = self.playable;
        let target = wanted.clamp(self.start_time, last.max(self.start_time));
        self.restart(sink, false);
        self.practice_seeks += 1;
        // Past the last object, that one is gone too.
        self.rules.start_at(wanted.max(target));
        if let Some(auto) = &mut self.auto {
            auto.seek(target);
        }
        self.pending_seek = Some(target);
        self.last_time = target;
    }
}
