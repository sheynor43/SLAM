//! Skipping the intro and the breaks, and the button for it.

use super::*;

/// The skips of `beatmap`'s breaks: as the intro's, to a second before the next object
/// starts to show. One too short for that is not offered. A file may put a break anywhere,
/// over objects too: the skip goes by the objects, from where the last one before it can
/// no longer be judged, never past one that is still to come.
pub(super) fn break_skips(beatmap: &Beatmap) -> Vec<(f64, f64, IntroSkip)> {
    let mut skips: Vec<_> = beatmap
        .breaks
        .iter()
        .filter(|b| b.end - b.start >= slam_osu::breaks::MIN_BREAK_DURATION)
        .filter_map(|b| {
            let objects = &beatmap.hit_objects;
            let next = objects.iter().find(|o| o.start_time > b.start)?;
            let judged = objects
                .iter()
                .filter(|o| o.start_time <= b.start)
                .map(|o| o.end_time() + slam_osu::hit_windows::MISS_WINDOW)
                .fold(b.start, f64::max);
            let shows = next.start_time - next.defaults.time_preempt;
            let skip = IntroSkip::new(shows, judged, judged);
            (next.start_time > judged).then_some((judged, next.start_time, skip))
        })
        .collect();
    skips.sort_by(|a, b| a.0.total_cmp(&b.0));
    skips
}

impl PlaySession {
    /// Places the skin's skip button for clicks (ADR-0141): the gameplay layout's
    /// `skip_button` element as drawn (with game scale), and `play-skip` frame size in
    /// display units. A hidden element or `None` leaves the skin style to skip keys.
    /// The fixed styles use their own screen box. Allocates; call it off the hot path.
    pub fn set_skip_button(
        &mut self,
        element: Option<&LayoutElement>,
        skin_size: Option<[f32; 2]>,
    ) {
        self.skip_button = element
            .filter(|e| e.visible && e.alpha > 0.0)
            .map(|e| (e.clone(), skin_size));
    }

    /// Sets how the skip button looks (ADR-0160), already resolved: [`SkipStyle::Skin`]
    /// only with the skin's `play-skip`. Lazer and SLAM use their fixed screen boxes.
    ///
    /// [`SkipStyle::Skin`]: crate::skip::SkipStyle::Skin
    pub fn set_skip_style(&mut self, style: crate::skip::SkipStyle) {
        self.skip_style = style;
    }

    /// The skip of the moment: that of the break `time` is in, when breaks can be skipped,
    /// else the intro's.
    pub(super) fn skip_at(&self, time: f64) -> &IntroSkip {
        // Before the play starts the skip is the intro's, whatever breaks the file has there.
        if self.skip_breaks && time >= self.gameplay_start_time {
            let after = self
                .break_skips
                .partition_point(|(start, ..)| *start <= time);
            if let Some((_, end, skip)) = after.checked_sub(1).map(|i| &self.break_skips[i])
                && time < *end
            {
                return skip;
            }
        }
        &self.skip
    }

    /// Whether `event` presses the skip button: a press of the left or right mouse button,
    /// or of an input bound to a gameplay button, with the pointer over it, while the intro
    /// can be skipped (ADR-0141). Unlike McOsu, any press counts (not only the first of
    /// several held keys) and the mouse buttons count with gameplay's mouse buttons off.
    // Ported from McOsu db2add2: src/App/Osu/Osu.cpp (update: m_bSkipScheduled), src/App/Osu/OsuHUD.cpp (getSkipClickRect)
    pub(super) fn presses_skip_button(&self, event: &InputEvent) -> bool {
        if self.phase != Phase::Playing
            || !self.skip_at(self.last_time).is_available(self.last_time)
        {
            return false;
        }
        let input = match event.kind {
            InputKind::MouseButton {
                button: MouseButton::Left | MouseButton::Right,
                down: true,
            } => return self.pointer_on_skip_button(),
            InputKind::MouseButton { button, down: true } => Input::Mouse(button),
            InputKind::Key {
                scancode,
                down: true,
            } => Input::Key(scancode),
            _ => return false,
        };
        self.binds_gameplay(input) && self.pointer_on_skip_button()
    }

    pub(super) fn pointer_on_skip_button(&self) -> bool {
        let Some(at) = self.pointer else {
            return false;
        };
        let [width, height] = self.input.layout().window_size();
        let [left, top, right, bottom] = match (self.skip_style, &self.skip_button) {
            (crate::skip::SkipStyle::Lazer, _) => {
                let unit = slam_ui::hud_layout::unit_scale(width, height)
                    / crate::hit_error::LAZER_PIXELS_PER_UNIT;
                crate::skip::lazer_area(width, height, unit)
            }
            (crate::skip::SkipStyle::Slam, _) => crate::skip::slam_area(width, height),
            (crate::skip::SkipStyle::Skin, Some((element, skin_size))) => {
                crate::hud::skip_button_area(element, width, height, *skin_size)
            }
            (_, None) => return false,
        };
        at.x >= left && at.x <= right && at.y >= top && at.y <= bottom
    }
}
