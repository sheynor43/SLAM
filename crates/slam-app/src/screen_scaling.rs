//! Screen scaling (ADR-0261): the play, or everything, drawn into a part of the window, with
//! black or the beatmap's blurred background around it. The update thread eases the area and
//! moves the pointer into it; the draw thread draws into the same area.

use slam_input::{InputEvent, InputKind};
use slam_render::Extent;
use slam_render::hal::ScissorRect;
use slam_ui::anim::ease_in_out_cubic;

use crate::settings::{Scaling, ScalingMode};

/// The least side of an area, pixels: below it nothing can be read or pressed.
const MIN_SIDE: u32 = 64;

/// What is drawn into the area, where it is and what is around it: the draw side's copy.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct ScalingFrame {
    pub mode: ScalingMode,
    /// The area's size and place, parts of the window: the place 0 is against the left or
    /// top edge, 1 against the right or bottom one, as lazer's.
    pub size: [f32; 2],
    pub place: [f32; 2],
    /// How dark the background around it is, and whether it is there at all (else black).
    pub dim: f32,
    pub background: bool,
}

impl ScalingFrame {
    /// The area on a window of `whole` pixels; `None` when it is the whole window, or
    /// `mode` is not the one in force.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Graphics/Containers/ScalingContainer.cs (updateSize)
    pub fn area(&self, mode: ScalingMode, whole: Extent) -> Option<ScissorRect> {
        if self.mode != mode || mode == ScalingMode::Off || self.size == [1.0, 1.0] {
            return None;
        }
        let side = |whole: u32, size: f32, place: f32| {
            let length = ((whole as f32 * size).round() as u32).clamp(MIN_SIDE.min(whole), whole);
            let start = ((whole - length) as f32 * place.clamp(0.0, 1.0)).round() as u32;
            (start, length)
        };
        let (x, width) = side(whole.width, self.size[0], self.place[0]);
        let (y, height) = side(whole.height, self.size[1], self.place[1]);
        (width > 0 && height > 0).then_some(ScissorRect {
            x,
            y,
            width,
            height,
        })
    }
}

/// The update side: follows the settings, easing the area to a new size or place.
#[derive(Clone, Copy, Debug, Default)]
pub struct ScreenScaling {
    from: [f32; 4],
    to: [f32; 4],
    since_ns: u64,
    started: bool,
    frame: ScalingFrame,
}

impl ScreenScaling {
    /// Takes `settings` at `now_ns`, the move to a new area taking `length_ns`. While
    /// `held` (a slider of the panel is dragged, and the panel itself is in the area) the
    /// area stays: it would move from under the pointer.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Overlays/Settings/Sections/Graphics/LayoutSettings.cs (TransferValueOnCommit)
    pub fn follow(&mut self, settings: &Scaling, held: bool, now_ns: u64, length_ns: u64) {
        let off = settings.mode == ScalingMode::Off;
        let wanted = if off {
            [1.0, 1.0, 0.5, 0.5]
        } else {
            [settings.width, settings.height, settings.x, settings.y]
        };
        let hold = held && self.frame.mode == ScalingMode::Everything;
        if !self.started {
            (self.from, self.to, self.started) = (wanted, wanted, true);
        } else if wanted != self.to && !hold {
            self.from = self.shown(now_ns, length_ns);
            self.to = wanted;
            self.since_ns = now_ns;
        }
        let shown = self.shown(now_ns, length_ns);
        // Turned off, the area grows to the window before the mode goes.
        if !hold && (!off || shown == self.to) {
            self.frame.mode = settings.mode;
        }
        self.frame.size = [shown[0], shown[1]];
        self.frame.place = [shown[2], shown[3]];
        self.frame.dim = settings.dim;
        self.frame.background = settings.background;
    }

    fn shown(&self, now_ns: u64, length_ns: u64) -> [f32; 4] {
        let t = ease_in_out_cubic(slam_ui::anim::progress(
            self.since_ns,
            now_ns,
            length_ns.max(1),
        ));
        if t >= 1.0 {
            return self.to;
        }
        std::array::from_fn(|i| self.from[i] + (self.to[i] - self.from[i]) * t)
    }

    pub fn frame(&self) -> ScalingFrame {
        self.frame
    }
}

/// `events` with the pointer moved into an area whose corner is `origin`, in window points.
/// `still` is where the pointer was when the area moved from under it: a move to there comes
/// first, no later than the first event and `now_ns`. Copies into `scratch` only when there
/// is a move to change or to add.
pub fn into_area<'a>(
    events: &'a [InputEvent],
    origin: [f32; 2],
    still: Option<[f32; 2]>,
    now_ns: u64,
    scratch: &'a mut Vec<InputEvent>,
) -> &'a [InputEvent] {
    let moves = |e: &InputEvent| matches!(e.kind, InputKind::MouseMove { .. });
    if still.is_none() && (origin == [0.0, 0.0] || !events.iter().any(moves)) {
        return events;
    }
    scratch.clear();
    if let Some([x, y]) = still {
        scratch.push(InputEvent {
            time_ns: events.first().map_or(now_ns, |e| e.time_ns),
            kind: InputKind::MouseMove {
                x: x - origin[0],
                y: y - origin[1],
            },
        });
    }
    scratch.extend(events.iter().map(|event| match event.kind {
        InputKind::MouseMove { x, y } => InputEvent {
            kind: InputKind::MouseMove {
                x: x - origin[0],
                y: y - origin[1],
            },
            ..*event
        },
        _ => *event,
    }));
    scratch
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Extent = Extent {
        width: 1920,
        height: 1080,
    };

    fn half() -> Scaling {
        Scaling {
            mode: ScalingMode::Everything,
            width: 0.5,
            height: 0.5,
            ..Scaling::default()
        }
    }

    #[test]
    fn the_area_is_placed_as_in_lazer() {
        let mut scaling = ScreenScaling::default();
        scaling.follow(&half(), false, 0, 100);
        let area = |s: &ScreenScaling| s.frame().area(ScalingMode::Everything, WINDOW).unwrap();
        assert_eq!(
            area(&scaling),
            ScissorRect {
                x: 480,
                y: 270,
                width: 960,
                height: 540
            }
        );
        let mut corner = ScreenScaling::default();
        corner.follow(
            &Scaling {
                x: 1.0,
                y: 0.0,
                ..half()
            },
            false,
            0,
            100,
        );
        assert_eq!((area(&corner).x, area(&corner).y), (960, 0));
        // Only for what the mode scales.
        assert_eq!(scaling.frame().area(ScalingMode::Gameplay, WINDOW), None);
    }

    #[test]
    fn a_new_size_is_eased_and_waits_for_a_held_slider() {
        let mut scaling = ScreenScaling::default();
        scaling.follow(&half(), false, 0, 100);
        let small = Scaling {
            width: 0.4,
            ..half()
        };
        scaling.follow(&small, true, 10, 100);
        assert_eq!(scaling.frame().size[0], 0.5);
        scaling.follow(&small, false, 20, 100);
        scaling.follow(&small, false, 70, 100);
        let middle = scaling.frame().size[0];
        assert!(middle < 0.5 && middle > 0.4);
        scaling.follow(&small, false, 120, 100);
        assert_eq!(scaling.frame().size[0], 0.4);
        // Turned off, it grows to the whole window first.
        let off = Scaling {
            mode: ScalingMode::Off,
            ..small
        };
        scaling.follow(&off, false, 130, 100);
        assert_eq!(scaling.frame().mode, ScalingMode::Everything);
        scaling.follow(&off, false, 230, 100);
        assert_eq!(scaling.frame().mode, ScalingMode::Off);
        assert_eq!(scaling.frame().area(ScalingMode::Off, WINDOW), None);
    }

    #[test]
    fn the_pointer_moves_into_the_area() {
        let event = InputEvent {
            time_ns: 7,
            kind: InputKind::MouseMove { x: 500.0, y: 300.0 },
        };
        let mut scratch = Vec::with_capacity(4);
        let moved = into_area(
            std::slice::from_ref(&event),
            [480.0, 270.0],
            None,
            0,
            &mut scratch,
        );
        assert_eq!(moved[0].kind, InputKind::MouseMove { x: 20.0, y: 30.0 });
        assert_eq!(moved[0].time_ns, 7);
        let same = into_area(
            std::slice::from_ref(&event),
            [0.0, 0.0],
            None,
            0,
            &mut scratch,
        );
        assert_eq!(same[0], event);
        // The area moved from under a pointer at rest: it is somewhere else in it.
        let still = into_area(&[], [480.0, 270.0], Some([500.0, 300.0]), 9, &mut scratch);
        assert_eq!(still.len(), 1);
        assert_eq!(still[0].kind, InputKind::MouseMove { x: 20.0, y: 30.0 });
        assert_eq!(still[0].time_ns, 9);
        // Back to the whole window, before what the player does.
        let back = into_area(
            std::slice::from_ref(&event),
            [0.0, 0.0],
            Some([1.0, 2.0]),
            9,
            &mut scratch,
        );
        assert_eq!(back[0].kind, InputKind::MouseMove { x: 1.0, y: 2.0 });
        assert_eq!((back[0].time_ns, back[1]), (7, event));
    }
}
