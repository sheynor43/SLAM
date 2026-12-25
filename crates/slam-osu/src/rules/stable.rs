//! The rules' stable side: lazer's legacy hit policy and McOsu's sliders (ADR-0208).

use super::*;

impl OsuRules {
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/UI/LegacyHitPolicy.cs (CheckHittable)
    /// A slider head (`head`) is not among the alive top-level objects, so it skips the stacking
    /// check and is tested against every alive object.
    pub(super) fn check_legacy(
        &self,
        i: usize,
        head: bool,
        time: f64,
        result: HitResult,
        alive_time: f64,
        hittable_range: f64,
    ) -> ClickAction {
        let target = &self.objects[i];
        let alive = || {
            self.live_range(alive_time)
                .filter(move |&j| self.objects[j].is_alive(alive_time))
        };

        // An unjudged stacked object directly before swallows the press.
        if !head && let Some(previous) = alive().take_while(|&j| j != i).last() {
            let previous = &self.objects[previous];
            if previous.stack_height > 0 && !previous.judged {
                return ClickAction::Ignore;
            }
        }

        if result == HitResult::None {
            return ClickAction::Shake;
        }

        for j in alive() {
            let other = &self.objects[j];
            if other.judged {
                continue;
            }
            if !head && j == i {
                break;
            }
            // 3 ms of leniency for slightly unsnapped objects.
            if other.end_time + 3.0 < target.start_time {
                return ClickAction::Shake;
            }
        }

        if (target.start_time - time).abs() < hittable_range {
            ClickAction::Hit
        } else {
            ClickAction::Shake
        }
    }

    // Ported from McOsu db2add20: src/App/Osu/OsuBeatmap.cpp (update: notelock (1), (2.1), (2.2), click events)
    // Ported from McOsu db2add20: src/App/Osu/OsuCircle.cpp (onClickEvent)
    // Ported from McOsu db2add20: src/App/Osu/OsuSlider.cpp (onClickEvent)
    /// Handles one press under [`HitPolicy::Stable`]. Stable updates its objects in order
    /// before handing them the press, so circles whose 50 window has passed by the press are
    /// missed first. Then the press goes through the alive objects in order, each blocked or
    /// not by the ones before it, until one judges by it.
    ///
    /// Slider heads whose 50 window has passed are missed with the circles, so they take no
    /// press.
    pub(super) fn press_stable(
        &mut self,
        event: &ActionEvent,
        held: Actions,
        log: &mut JudgementLog,
    ) {
        let alive_time = self.time;
        let time = event.time;
        self.miss_passed_circles(time, alive_time, held, log);

        let mut block = false;
        for i in self.live_range(alive_time) {
            let o = &self.objects[i];
            if !o.is_alive(alive_time) || o.judged {
                continue;
            }
            let blocked = block;
            block = !self.stable_unblocks_next(i);

            if self.is_blocking(i) && !self.blocking_judged(i) {
                self.objects[i].take_press(event.position);
            }
            let o = &self.objects[i];
            let under = o.hit_area_contains(self.options.object_motion, alive_time, event.position);
            match self.objects[i].kind {
                Kind::Circle if under => {
                    if blocked {
                        self.shake(i, time);
                        continue;
                    }
                    let result = self.hit_windows.result_for(self.time_offset(i, time));
                    if result != HitResult::None {
                        self.judge(i, time, result, alive_time, log);
                        return;
                    }
                }
                Kind::Slider(s) if under && !blocked => {
                    let slider = &self.sliders[s];
                    if slider.head_alive(alive_time)
                        && !slider.head_judged()
                        && self.hit_windows.result_for(self.time_offset(i, time)) != HitResult::None
                    {
                        self.press_head(i, s, event, held, alive_time, log);
                        return;
                    }
                }
                _ => {}
            }
        }
    }

    // Ported from McOsu db2add20: src/App/Osu/OsuBeatmap.cpp (update: notelock (1))
    /// Whether unfinished object `i` lets the objects after it be hit under
    /// [`HitPolicy::Stable`]: only a spinner, or a slider whose head is judged, and only when
    /// the next object starts within its end plus [`STABLE_NOTE_LOCK_TOLERANCE`].
    pub(super) fn stable_unblocks_next(&self, i: usize) -> bool {
        let o = &self.objects[i];
        let releases = match o.kind {
            Kind::Circle => false,
            Kind::Slider(s) => self.sliders[s].head_judged(),
            Kind::Spinner(_) => true,
        };
        // Stable's `getTime() + getDuration()`, in whole milliseconds.
        let end = o.start_time.trunc() + (o.end_time - o.start_time).trunc();
        releases
            && self
                .objects
                .get(i + 1)
                .is_some_and(|next| next.start_time.trunc() <= end + STABLE_NOTE_LOCK_TOLERANCE)
    }

    // Ported from McOsu db2add20: src/App/Osu/OsuCircle.cpp (update)
    // Ported from McOsu db2add20: src/App/Osu/OsuSlider.cpp (update: wait for a miss)
    /// Misses the alive circles and slider heads whose 50 window has passed at `time`, and the
    /// heads of sliders whose end has come, in object order, as stable's update does before
    /// its objects take a press.
    pub(super) fn miss_passed_circles(
        &mut self,
        time: f64,
        alive_time: f64,
        held: Actions,
        log: &mut JudgementLog,
    ) {
        for i in self.live_range(alive_time) {
            let o = &self.objects[i];
            // A stable slider whose end has come misses its head as well: stable updates it
            // to its end before the press could reach the head.
            let ended = matches!(o.kind, Kind::Slider(s) if self.sliders[s].stable_ended(time));
            if !o.is_alive(alive_time)
                || o.judged
                || (self.hit_windows.can_be_hit(self.time_offset(i, time)) && !ended)
            {
                continue;
            }
            match o.kind {
                Kind::Circle => self.judge(i, time, HitResult::Miss, alive_time, log),
                Kind::Slider(s) => self.miss_stable_head(i, s, time, alive_time, held, log),
                Kind::Spinner(_) => {}
            }
        }
    }

    /// Misses the head of stable slider `i` (state `s`) at `time` if it is alive and not
    /// judged yet; the key `held` then, if it was the last pressed, becomes the head's key.
    pub(super) fn miss_stable_head(
        &mut self,
        i: usize,
        s: usize,
        time: f64,
        alive_time: f64,
        held: Actions,
        log: &mut JudgementLog,
    ) {
        let slider = &self.sliders[s];
        if !slider.is_stable() || !slider.head_alive(alive_time) || slider.head_judged() {
            return;
        }
        let miss = slider.head_max_result().min_result();
        self.judge_head(i, s, time, miss, alive_time, log);
        self.sliders[s].stable_set_down_key(self.last_pressed, held);
    }

    // Ported from McOsu db2add20: src/App/Osu/OsuSlider.cpp (update)
    /// Updates alive, unjudged stable slider `i` (state `s`) at `time` with `held` actions, in
    /// stable's order: the key and the cursor, the head (missed once its 50 window has
    /// passed), ticks and repeats, the end at its check (ADR-0208), then at the end the slider
    /// itself. A head not judged by the end is missed then.
    pub(super) fn update_stable_slider(
        &mut self,
        i: usize,
        s: usize,
        time: f64,
        held: Actions,
        log: &mut JudgementLog,
    ) {
        self.sliders[s].stable_begin_update(time, held);
        if !self.hit_windows.can_be_hit(self.time_offset(i, time)) {
            self.miss_stable_head(i, s, time, time, held, log);
        }
        if !self.sliders[s].stable_update_nested(i, time, held, log) {
            return;
        }
        if !self.sliders[s].head_judged() {
            let miss = self.sliders[s].head_max_result().min_result();
            self.judge_head(i, s, time, miss, time, log);
        }
        let result = self.sliders[s].stable_finish(i, time, log);
        self.mark_judged(i, time, slider::JUDGED_LIFETIME);
        self.objects[i].result = Some(result);
        // The slider's parts carry its combo: the result only counts.
        log.apply(Judgement {
            object: ObjectRef {
                index: i as u32,
                nested: None,
            },
            time,
            result,
            max_result: HitResult::Great,
            keeps_combo: true,
        });
    }
}
