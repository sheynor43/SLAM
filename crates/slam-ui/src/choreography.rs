//! Storyboarded screen transitions (ADR-0210, ADR-0236): timing helpers the screens share and the logo
//! that flies between screens.
//!
//! Storyboards are written in milliseconds at animation speed 1 (`docs/design/mockups/
//! storyboard-*.png`). A screen gets its time into the storyboard from
//! [`crate::screen::Stage::storyboard_ms`] and turns it into the progress of each of its
//! parts with [`part`] and [`wave`]. The logo belongs to none of the screens: the
//! application flies it over the stack with a [`LogoFlight`] and the screens leave theirs
//! out meanwhile. Pure and allocation-free.

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::{Shape, ShapeBatch};

use crate::anim::{ease_out_cubic, progress};

/// Real duration of a storyboard relative to its reference clock (ADR-0245).
pub const STORYBOARD_TIME_SCALE: f32 = 0.8;

/// Menu → song select (`storyboard-menu.png`).
pub const MENU_TO_SONG_SELECT_MS: f32 = 750.0;
/// Song select → main menu: the menu storyboard backwards, quicker (*по логике*).
pub const SONG_SELECT_TO_MENU_MS: f32 = 500.0;
/// Song select → player loader or play: the song select's part (`storyboard-play.png`).
pub const SONG_SELECT_TO_PLAY_MS: f32 = 450.0;
/// Play → results (`storyboard-results.png`): the pause after the last object, the panels
/// coming in and the numbers counting up.
pub const PLAY_TO_RESULTS_MS: f32 = 600.0;
/// The results opened from the song select (a local score) and closed again, to the song
/// select or to the next play (ADR-0249).
pub const SONG_SELECT_TO_RESULTS_MS: f32 = 420.0;
pub const RESULTS_AWAY_MS: f32 = 380.0;
/// The player left a play: its picture darkens and the song select comes back in over it
/// (ADR-0249).
pub const PLAY_AWAY_MS: f32 = 500.0;
/// The same from SLAM's own pause or fail menu, whose parts fly apart over the picture first
/// (ADR-0260).
pub const PLAY_SCATTER_MS: f32 = 900.0;

/// The HUD layouts screen coming in, and going out (ADR-0252).
pub const LAYOUTS_IN_MS: f32 = 480.0;
pub const LAYOUTS_OUT_MS: f32 = 360.0;

/// The parts of the HUD layouts screen that move on their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutsPart {
    /// The title and the buttons, from above.
    Header,
    /// The list, from the left.
    List,
    /// The big picture's panel, from the right.
    Picture,
    /// The keys' hints, from below.
    Hints,
}

/// Where a part of the HUD layouts screen is: coming in, the list and the picture slide in
/// from their sides with a light spring, the header from above, the hints last; going out,
/// they leave the same ways together.
pub fn layouts_part(stage: crate::screen::Stage, part: LayoutsPart) -> PartPose {
    use crate::screen::Stage;
    let (start, dx, dy) = match part {
        LayoutsPart::Header => (0.0, 0.0, -0.06),
        LayoutsPart::List => (0.08, -0.12, 0.0),
        LayoutsPart::Picture => (0.16, 0.12, 0.0),
        LayoutsPart::Hints => (0.35, 0.0, 0.05),
    };
    let (away, opacity) = match stage {
        Stage::Rest => return PartPose::REST,
        Stage::Enter { t, .. } => (
            1.0 - spring(part_t(t, start, 1.0 - start)),
            part_t(t, start, 0.4),
        ),
        Stage::Leave { t, .. } => (crate::anim::ease_in_cubic(t), 1.0 - part_t(t, 0.1, 0.8)),
    };
    PartPose {
        dx: dx * away,
        dy: dy * away,
        opacity,
    }
}

/// The HUD layout editor coming in from the layouts screen, and going back
/// (`storyboard-hudeditor.png`).
pub const EDITOR_IN_MS: f32 = 520.0;
pub const EDITOR_OUT_MS: f32 = 380.0;

/// The parts of the editor that move on their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorPart {
    /// The ground that covers the screen before.
    Backdrop,
    /// The menus, from above.
    TopBar,
    /// The components and layers, from the left.
    Left,
    /// The properties, from the right.
    Right,
    /// The controls about the canvas, from below.
    Middle,
    /// The elements' boxes, over the picture once it has arrived.
    Frames,
}

/// Where a part of the editor is.
pub fn editor_part(stage: crate::screen::Stage, part: EditorPart) -> PartPose {
    use crate::screen::Stage;
    // Start and length in the way in, the shift it comes from.
    let (start, length, dx, dy) = match part {
        EditorPart::Backdrop => (0.0, 180.0, 0.0, 0.0),
        EditorPart::TopBar => (180.0, 200.0, 0.0, -0.06),
        EditorPart::Left => (200.0, 240.0, -0.16, 0.0),
        EditorPart::Right => (200.0, 240.0, 0.18, 0.0),
        EditorPart::Middle => (280.0, 220.0, 0.0, 0.05),
        EditorPart::Frames => (340.0, 180.0, 0.0, 0.0),
    };
    let (away, opacity) = match stage {
        Stage::Rest => return PartPose::REST,
        Stage::Enter { t, .. } => {
            let now = t * EDITOR_IN_MS;
            (
                1.0 - spring(part_t(now, start, length)),
                part_t(now, start, length * 0.6),
            )
        }
        // The panels and the boxes leave first; the ground goes as the picture lands.
        Stage::Leave { t, .. } => {
            let now = t * EDITOR_OUT_MS;
            let (start, length) = if part == EditorPart::Backdrop {
                (160.0, 220.0)
            } else {
                (0.0, 200.0)
            };
            let gone = crate::anim::ease_in_cubic(part_t(now, start, length));
            (gone, 1.0 - gone)
        }
    };
    PartPose {
        dx: dx * away,
        dy: dy * away,
        opacity,
    }
}

/// How far the picture is from its place on the layouts screen (0) to the canvas (1).
pub fn editor_flight(stage: crate::screen::Stage) -> f32 {
    use crate::screen::Stage;
    match stage {
        Stage::Rest => 1.0,
        Stage::Enter { t, .. } => {
            crate::anim::ease_out_cubic(part_t(t * EDITOR_IN_MS, 80.0, 200.0))
        }
        Stage::Leave { t, .. } => {
            1.0 - crate::anim::ease_out_cubic(part_t(t * EDITOR_OUT_MS, 140.0, 240.0))
        }
    }
}

/// How far the `index`-th card of a panel has risen, 0 to 1.
pub fn editor_wave(stage: crate::screen::Stage, index: usize) -> f32 {
    use crate::screen::Stage;
    match stage {
        Stage::Enter { t, .. } => {
            let step = 120.0 / 24.0;
            crate::anim::ease_out_cubic(wave(t * EDITOR_IN_MS, 260.0, step, index.min(24), 140.0))
        }
        _ => 1.0,
    }
}

/// Progress of a part of a storyboard that starts at `start_ms` and lasts `length_ms`, at
/// `now_ms` into it: 0 before, 1 after, linear in between.
pub fn part(now_ms: f32, start_ms: f32, length_ms: f32) -> f32 {
    if length_ms <= 0.0 {
        return if now_ms >= start_ms { 1.0 } else { 0.0 };
    }
    ((now_ms - start_ms) / length_ms).clamp(0.0, 1.0)
}

/// Like [`part`] for the `index`-th of several elements that come one after another,
/// `step_ms` apart: a wave (ADR-0210, «элементы появляются не разом, а волной»).
pub fn wave(now_ms: f32, start_ms: f32, step_ms: f32, index: usize, length_ms: f32) -> f32 {
    part(now_ms, start_ms + step_ms * index as f32, length_ms)
}

/// The storyboards' light spring: past the target by about 3 %, then back. The curve of
/// [`crate::anim::ease_out_back`] with a smaller overshoot constant.
pub fn spring(t: f32) -> f32 {
    const BACK: f32 = 0.9;
    let t = t.clamp(0.0, 1.0) - 1.0;
    t * t * ((BACK + 1.0) * t + BACK) + 1.0
}

/// How far the main menu's buttons have gone off to the right, for button `index` of
/// `count`, and how far the bar has folded, both 0 at rest and 1 gone, at `stage`
/// (`storyboard-menu.png`: from 90 ms the buttons leave one after another, the bar folds
/// in height). Coming back from the song select it runs backwards with a spring.
pub fn menu_away(stage: crate::screen::Stage, index: usize, count: usize) -> (f32, f32) {
    use crate::anim::ease_in_cubic;
    use crate::screen::Stage;
    let from_right = count.saturating_sub(index + 1);
    match stage {
        Stage::Rest => (0.0, 0.0),
        Stage::Leave { t, .. } => {
            let ms = t * MENU_TO_SONG_SELECT_MS;
            (
                ease_in_cubic(wave(ms, 90.0, 35.0, from_right, 220.0)),
                ease_in_cubic(part(ms, 90.0, 200.0)),
            )
        }
        Stage::Enter { t, .. } => {
            let ms = t * SONG_SELECT_TO_MENU_MS;
            (
                1.0 - spring(wave(ms, 150.0, 35.0, index, 260.0)),
                1.0 - ease_out_cubic(part(ms, 100.0, 220.0)),
            )
        }
    }
}

/// How the results come in from the play (`storyboard-results.png`): they rise from below
/// with a light spring and fade in. The play's last frame is not kept under them (its scene
/// goes with its screen), so the storyboard's pause after the last object is left out: the
/// results start rising at once rather than after a blank moment (ADR-0236).
/// Returns the opacity and the lift as a part of the window's height (positive is down).
pub fn results_rise(stage: crate::screen::Stage) -> (f32, f32) {
    use crate::screen::Stage;
    /// How far below their place the results start, of the window's height.
    const RISE: f32 = 0.08;
    match stage {
        Stage::Enter { t, back: false } => {
            let ms = t * PLAY_TO_RESULTS_MS;
            let rise = spring(part(ms, 0.0, 500.0));
            (part(ms, 0.0, 200.0), (1.0 - rise) * RISE)
        }
        Stage::Rest | Stage::Enter { back: true, .. } => (1.0, 0.0),
        Stage::Leave { t, .. } => (1.0 - t, 0.0),
    }
}

/// The parts of the results screen B that move on their own in its storyboards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResultsPart {
    /// The left column: the title, the rank and the numbers.
    Left,
    /// A card of the middle and right columns, `0` the first to rise (the results' own
    /// entrance raises them coming in; leaving they go the other way round).
    Card(usize),
    /// The bar of buttons along the bottom.
    Bar,
}

/// Where a part of the results screen B is (ADR-0249): coming in, the left column slides
/// in from the left and the bar rises from below while the cards rise by the screen's own
/// entrance; going out, the cards drop away one after another from the last, the left
/// column slides back out and the bar sinks, each fading as it goes.
pub fn results_part(stage: crate::screen::Stage, part: ResultsPart, cards: usize) -> PartPose {
    use crate::anim::ease_in_cubic;
    use crate::screen::Stage;
    match stage {
        Stage::Rest | Stage::Enter { back: true, .. } => PartPose::REST,
        Stage::Enter { t, back: false } => match part {
            ResultsPart::Left => {
                let k = spring(part_t(t, 0.0, 0.6));
                PartPose {
                    dx: -0.05 * (1.0 - k),
                    dy: 0.0,
                    opacity: part_t(t, 0.0, 0.35),
                }
            }
            ResultsPart::Card(_) => PartPose::REST,
            ResultsPart::Bar => {
                let k = ease_out_cubic(part_t(t, 0.2, 0.55));
                PartPose {
                    dx: 0.0,
                    dy: 0.09 * (1.0 - k),
                    opacity: part_t(t, 0.2, 0.3),
                }
            }
        },
        Stage::Leave { t, .. } => {
            let (start, length, dx, dy) = match part {
                ResultsPart::Card(i) => {
                    // The last to rise goes first.
                    let order = cards.saturating_sub(1).saturating_sub(i) as f32;
                    (0.06 * order, 0.5, 0.0, 0.07)
                }
                ResultsPart::Left => (0.15, 0.55, -0.06, 0.0),
                ResultsPart::Bar => (0.0, 0.45, 0.0, 0.1),
            };
            let k = ease_in_cubic(part_t(t, start, length));
            PartPose {
                dx: dx * k,
                dy: dy * k,
                opacity: 1.0 - k,
            }
        }
    }
}

/// [`part`] on the stage's own 0..1 time.
fn part_t(t: f32, start: f32, length: f32) -> f32 {
    ((t - start) / length).clamp(0.0, 1.0)
}

/// Where a part of the song select is in its storyboards, as offsets in parts of the window
/// and an opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PartPose {
    /// Horizontal shift, of the window's width; positive is to the right.
    pub dx: f32,
    /// Vertical shift, of the window's height; positive is down.
    pub dy: f32,
    pub opacity: f32,
}

impl PartPose {
    /// A part at rest.
    pub const REST: PartPose = PartPose {
        dx: 0.0,
        dy: 0.0,
        opacity: 1.0,
    };

    /// Whether it changes nothing.
    pub fn is_rest(self) -> bool {
        self == PartPose::REST
    }
}

/// How far the song select's parts travel in its storyboards, of the window.
const PANEL_TRAVEL: f32 = 0.4;
const SEARCH_TRAVEL: f32 = 0.12;
const CARD_TRAVEL: f32 = 0.5;
const FOOTER_TRAVEL: f32 = 0.1;

/// The song select's parts: its left panel, its search line and its footer
/// (`storyboard-menu.png`: from 250 ms the search drops from above and the panel comes in
/// from the left with a spring; `storyboard-play.png`: leaving, the panels go left).
/// Returns the panel's, the search line's and the footer's poses.
pub fn song_select_frame(stage: crate::screen::Stage) -> [PartPose; 3] {
    use crate::anim::ease_in_cubic;
    use crate::screen::Stage;
    match stage {
        Stage::Enter { t, back: false } => {
            let ms = t * MENU_TO_SONG_SELECT_MS;
            let panel = spring(part(ms, 250.0, 380.0));
            let search = ease_out_cubic(part(ms, 250.0, 260.0));
            [
                PartPose {
                    dx: -(1.0 - panel) * PANEL_TRAVEL,
                    dy: 0.0,
                    opacity: part(ms, 250.0, 150.0),
                },
                PartPose {
                    dx: 0.0,
                    dy: -(1.0 - search) * SEARCH_TRAVEL,
                    opacity: part(ms, 250.0, 150.0),
                },
                // The footer comes up on its own with the screen (ADR-0175).
                PartPose::REST,
            ]
        }
        Stage::Leave { t, back } => {
            let length = if back {
                SONG_SELECT_TO_MENU_MS
            } else {
                SONG_SELECT_TO_PLAY_MS
            };
            let gone = ease_in_cubic(part(t * length, 0.0, 280.0));
            let opacity = 1.0 - gone;
            [
                PartPose {
                    dx: -gone * PANEL_TRAVEL,
                    dy: 0.0,
                    opacity,
                },
                PartPose {
                    dx: 0.0,
                    dy: -gone * SEARCH_TRAVEL,
                    opacity,
                },
                PartPose {
                    dx: 0.0,
                    dy: gone * FOOTER_TRAVEL,
                    opacity,
                },
            ]
        }
        // Back over a play or results that went (ADR-0249): the panels come in again once
        // the screen over them has mostly gone.
        Stage::Enter { t, back: true } => {
            let panel = spring(part_t(t, BACK_START, 0.55));
            let search = ease_out_cubic(part_t(t, BACK_START, 0.4));
            let footer = ease_out_cubic(part_t(t, BACK_START, 0.45));
            let opacity = part_t(t, BACK_START, 0.2);
            [
                PartPose {
                    dx: -(1.0 - panel) * PANEL_TRAVEL,
                    dy: 0.0,
                    opacity,
                },
                PartPose {
                    dx: 0.0,
                    dy: -(1.0 - search) * SEARCH_TRAVEL,
                    opacity,
                },
                PartPose {
                    dx: 0.0,
                    dy: (1.0 - footer) * FOOTER_TRAVEL,
                    opacity,
                },
            ]
        }
        Stage::Rest => [PartPose::REST; 3],
    }
}

/// Where the song select starts coming back in, of the storyboard back to it.
const BACK_START: f32 = 0.3;

/// How opaque the song select's background is coming back over a play that went
/// (ADR-0249): it fades in over the play's last picture as its panels come in.
pub fn song_select_back_background(stage: crate::screen::Stage) -> f32 {
    match stage {
        // Over the play's last picture, never through black, and late enough for the
        // menu's parts to be seen leaving.
        crate::screen::Stage::Enter { t, back: true } => {
            crate::anim::ease_in_out_cubic(part_t(t, 0.12, 0.45))
        }
        _ => 1.0,
    }
}

/// A card of the song select's list `distance` rows from the middle of the view: coming in
/// from the right in a wave from the middle out with a spring (`storyboard-menu.png`), or
/// going off to the right in a wave (`storyboard-play.png`).
pub fn song_select_card(stage: crate::screen::Stage, distance: usize) -> PartPose {
    use crate::anim::ease_in_cubic;
    use crate::screen::Stage;
    match stage {
        Stage::Enter { t, back: false } => {
            let ms = t * MENU_TO_SONG_SELECT_MS;
            let start = 250.0 + 28.0 * distance as f32;
            let p = spring(part(ms, start, 380.0));
            PartPose {
                dx: (1.0 - p) * CARD_TRAVEL,
                dy: 0.0,
                opacity: part(ms, start, 120.0),
            }
        }
        Stage::Leave { t, back } => {
            let length = if back {
                SONG_SELECT_TO_MENU_MS
            } else {
                SONG_SELECT_TO_PLAY_MS
            };
            let gone = ease_in_cubic(wave(t * length, 0.0, 22.0, distance, 260.0));
            PartPose {
                dx: gone * CARD_TRAVEL,
                dy: 0.0,
                opacity: 1.0 - gone,
            }
        }
        Stage::Enter { t, back: true } => {
            let start = (BACK_START + 0.035 * distance as f32).min(0.5);
            let p = spring(part_t(t, start, 0.5));
            PartPose {
                dx: (1.0 - p) * CARD_TRAVEL,
                dy: 0.0,
                opacity: part_t(t, start, 0.15),
            }
        }
        Stage::Rest => PartPose::REST,
    }
}

/// How opaque a screen's own background is at `stage`: a screen coming in over another
/// shows its background only once the other's parts have moved (from 45 % of the way to
/// 85 %), a screen closing over the one it uncovers takes its background away first (in
/// the first 40 %), so neither hides the other's storyboard part.
pub fn background_fade(stage: crate::screen::Stage) -> f32 {
    use crate::screen::Stage;
    match stage {
        Stage::Enter { t, back: false } => part(t, 0.45, 0.4),
        Stage::Leave { t, back: true } => 1.0 - part(t, 0.0, 0.4),
        Stage::Rest | Stage::Enter { back: true, .. } | Stage::Leave { back: false, .. } => 1.0,
    }
}

/// Where and how large the logo is drawn, in window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LogoPlace {
    pub centre: [f32; 2],
    /// Across the logo's disc.
    pub size: f32,
    /// 0 invisible, 1 opaque.
    pub opacity: f32,
}

impl LogoPlace {
    /// The place `t` of the way from `self` to `to`.
    pub fn lerp(self, to: LogoPlace, t: f32) -> LogoPlace {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        LogoPlace {
            centre: [
                mix(self.centre[0], to.centre[0]),
                mix(self.centre[1], to.centre[1]),
            ],
            size: mix(self.size, to.size),
            opacity: mix(self.opacity, to.opacity),
        }
    }
}

/// How far the logo grows when pressed before it flies (the storyboards' «пульсирует»).
const PULSE: f32 = 0.08;

/// The logo flying between two screens: from `from` to `to`, after an optional pulse.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LogoFlight {
    pub from: LogoPlace,
    pub to: LogoPlace,
    start_ns: u64,
    /// The pulse before the flight; 0 for none.
    pulse_ns: u64,
    /// The flight itself.
    flight_ns: u64,
    /// How much the logo is the main menu's own at either end, 0 to 1.
    menu_share: [f32; 2],
}

impl LogoFlight {
    /// A flight starting at `start_ns`: a pulse `pulse_ns` long, then `flight_ns` of flight.
    /// Both already scaled by the animation speed.
    pub fn new(
        from: LogoPlace,
        to: LogoPlace,
        start_ns: u64,
        pulse_ns: u64,
        flight_ns: u64,
    ) -> LogoFlight {
        LogoFlight {
            from,
            to,
            start_ns,
            pulse_ns,
            flight_ns,
            menu_share: [0.0; 2],
        }
    }

    /// The flight with the main menu's share of the logo at its start and at its end: 1 where
    /// the menu draws the logo before or after the flight, with its own beat and parallax.
    pub fn with_menu_share(self, from: f32, to: f32) -> LogoFlight {
        LogoFlight {
            menu_share: [from, to],
            ..self
        }
    }

    /// How much the logo is the main menu's own at `now_ns`, 0 to 1. Goes with the place, so
    /// that neither end of the flight shows a change.
    pub fn menu_share(&self, now_ns: u64) -> f32 {
        let [from, to] = self.menu_share;
        from + (to - from) * self.flown(now_ns)
    }

    /// When it lands.
    pub fn end_ns(&self) -> u64 {
        self.start_ns
            .saturating_add(self.pulse_ns)
            .saturating_add(self.flight_ns)
    }

    /// Whether it has landed at `now_ns`.
    pub fn is_done(&self, now_ns: u64) -> bool {
        now_ns >= self.end_ns()
    }

    /// Where the logo is at `now_ns`.
    pub fn place(&self, now_ns: u64) -> LogoPlace {
        let pulse = progress(self.start_ns, now_ns, self.pulse_ns);
        if self.pulse_ns > 0 && pulse < 1.0 {
            let grow = 1.0 + PULSE * (pulse * std::f32::consts::PI).sin();
            return LogoPlace {
                size: self.from.size * grow,
                ..self.from
            };
        }
        self.from.lerp(self.to, self.flown(now_ns))
    }

    /// How much of the way is behind it at `now_ns`, eased; exactly 1 once it has landed.
    fn flown(&self, now_ns: u64) -> f32 {
        ease_out_cubic(progress(
            self.start_ns.saturating_add(self.pulse_ns),
            now_ns,
            self.flight_ns,
        ))
    }
}

/// Dots of the loading arc at most.
pub const ARC_DOTS: usize = 48;

/// How much of a turn the loading arc covers.
const ARC_LENGTH: f32 = 0.28;

/// The loading arc around the logo of `place` (ADR-0246): a stroke a quarter of a turn
/// long that has turned `turns` round from the top, clockwise, its tail fading. Round dots
/// close enough to read as one stroke, as the volume rings draw theirs. `alpha` 0 draws
/// nothing. At most [`ARC_DOTS`] shapes; does not allocate once the batch has room.
pub fn push_loading_arc(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    place: LogoPlace,
    turns: f32,
    colour: Color,
    alpha: f32,
) {
    let alpha = alpha * place.opacity;
    if alpha <= 0.0 || place.size <= 0.0 {
        return;
    }
    let stroke = (place.size * 0.035).max(1.5);
    // Just outside the disc.
    let radius = place.size * 0.5 + stroke * 1.6;
    let [cx, cy] = place.centre;
    let length = std::f32::consts::TAU * ARC_LENGTH * radius;
    let steps = ((length / (stroke * 0.35)).ceil() as usize).clamp(2, ARC_DOTS) - 1;
    for k in 0..=steps {
        let along = k as f32 / steps as f32;
        // The head leads at `turns`; the tail trails behind it and fades.
        let angle = std::f32::consts::TAU * (turns - ARC_LENGTH * (1.0 - along));
        let at = [
            cx + radius * angle.sin() - stroke / 2.0,
            cy - radius * angle.cos() - stroke / 2.0,
        ];
        shapes.push_shape(&Shape {
            radius: stroke / 2.0,
            ..Shape::new(
                white.texture,
                white.uv,
                at,
                [stroke, stroke],
                Color {
                    a: colour.a * alpha * (0.15 + 0.85 * along),
                    ..colour
                },
            )
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layouts_screen_comes_in_to_its_place_and_goes_out_of_sight() {
        use crate::screen::Stage;
        for part in [
            LayoutsPart::Header,
            LayoutsPart::List,
            LayoutsPart::Picture,
            LayoutsPart::Hints,
        ] {
            let at = |stage| layouts_part(stage, part);
            let first = at(Stage::Enter {
                t: 0.0,
                back: false,
            });
            assert_eq!(first.opacity, 0.0);
            assert!(first.dx != 0.0 || first.dy != 0.0);
            let last = at(Stage::Enter {
                t: 1.0,
                back: false,
            });
            assert_eq!(last.opacity, 1.0);
            assert!(last.dx.abs() < 1e-5 && last.dy.abs() < 1e-5);
            assert_eq!(at(Stage::Leave { t: 0.0, back: true }).opacity, 1.0);
            assert_eq!(at(Stage::Leave { t: 1.0, back: true }).opacity, 0.0);
        }
    }

    const MS: u64 = 1_000_000;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn parts_and_waves_follow_the_storyboard_clock() {
        assert_eq!(part(100.0, 200.0, 300.0), 0.0);
        assert!(close(part(350.0, 200.0, 300.0), 0.5));
        assert_eq!(part(900.0, 200.0, 300.0), 1.0);
        assert_eq!(part(200.0, 200.0, 0.0), 1.0);
        assert_eq!(part(199.0, 200.0, 0.0), 0.0);
        // The third element of a wave 40 ms apart starts 80 ms late.
        assert_eq!(wave(280.0, 200.0, 40.0, 2, 100.0), 0.0);
        assert!(close(wave(330.0, 200.0, 40.0, 2, 100.0), 0.5));
    }

    #[test]
    fn the_spring_overshoots_a_little_and_lands() {
        assert_eq!(spring(0.0), 0.0);
        assert!(close(spring(1.0), 1.0));
        let peak = (0..=100)
            .map(|i| spring(i as f32 / 100.0))
            .fold(0.0, f32::max);
        assert!(peak > 1.01 && peak < 1.06, "peak {peak}");
    }

    #[test]
    fn the_menu_buttons_leave_from_the_right_and_come_back() {
        use crate::screen::Stage;
        let leave = |ms: f32| Stage::Leave {
            t: ms / MENU_TO_SONG_SELECT_MS,
            back: false,
        };
        assert_eq!(menu_away(Stage::Rest, 0, 3), (0.0, 0.0));
        assert_eq!(menu_away(leave(90.0), 2, 3), (0.0, 0.0));
        // The rightmost button goes first.
        let (right, _) = menu_away(leave(200.0), 2, 3);
        let (left, _) = menu_away(leave(200.0), 0, 3);
        assert!(right > left && left >= 0.0);
        assert_eq!(menu_away(leave(MENU_TO_SONG_SELECT_MS), 0, 3), (1.0, 1.0));
        let enter = |ms: f32| Stage::Enter {
            t: ms / SONG_SELECT_TO_MENU_MS,
            back: true,
        };
        assert_eq!(menu_away(enter(0.0), 1, 3), (1.0, 1.0));
        let (away, fold) = menu_away(enter(SONG_SELECT_TO_MENU_MS), 1, 3);
        assert!(away.abs() < 1e-4 && fold.abs() < 1e-4);
    }

    #[test]
    fn the_results_rise_at_once_with_a_spring() {
        use crate::screen::Stage;
        let at = |ms: f32| {
            results_rise(Stage::Enter {
                t: ms / PLAY_TO_RESULTS_MS,
                back: false,
            })
        };
        assert_eq!(at(0.0).0, 0.0);
        // No blank pause: they are on their way from the first frames.
        let (alpha, lift) = at(100.0);
        assert!(alpha > 0.0 && lift > 0.0);
        let (alpha, lift) = at(PLAY_TO_RESULTS_MS);
        assert_eq!(alpha, 1.0);
        assert!(lift.abs() < 1e-4);
        assert_eq!(results_rise(Stage::Rest), (1.0, 0.0));
    }

    #[test]
    fn the_song_select_comes_in_in_a_wave_and_leaves_to_the_sides() {
        use crate::screen::Stage;
        let enter = |ms: f32| Stage::Enter {
            t: ms / MENU_TO_SONG_SELECT_MS,
            back: false,
        };
        // Nothing of the list before 250 ms; the middle card first, the far ones later.
        assert_eq!(song_select_card(enter(200.0), 0).opacity, 0.0);
        let middle = song_select_card(enter(400.0), 0);
        let far = song_select_card(enter(400.0), 4);
        assert!(middle.dx < far.dx, "{middle:?} {far:?}");
        assert!(song_select_card(enter(MENU_TO_SONG_SELECT_MS), 0).dx.abs() < 1e-4);
        let [panel, search, footer] = song_select_frame(enter(300.0));
        assert!(panel.dx < 0.0 && search.dy < 0.0);
        assert!(footer.is_rest());
        let [panel, ..] = song_select_frame(enter(MENU_TO_SONG_SELECT_MS));
        assert!(panel.dx.abs() < 1e-4 && panel.opacity == 1.0);
        // Leaving for the play the cards go right, the panel left, the footer down.
        let leave = Stage::Leave {
            t: 200.0 / SONG_SELECT_TO_PLAY_MS,
            back: false,
        };
        assert!(song_select_card(leave, 0).dx > 0.0);
        let [panel, search, footer] = song_select_frame(leave);
        assert!(panel.dx < 0.0 && search.dy < 0.0 && footer.dy > 0.0);
        let done = Stage::Leave { t: 1.0, back: true };
        assert_eq!(song_select_frame(done)[0].opacity, 0.0);
        assert_eq!(song_select_card(Stage::Rest, 3), PartPose::REST);
    }

    #[test]
    fn backgrounds_keep_out_of_the_other_screens_way() {
        use crate::screen::Stage;
        let enter = |t| Stage::Enter { t, back: false };
        assert_eq!(background_fade(enter(0.4)), 0.0);
        assert!((background_fade(enter(0.65)) - 0.5).abs() < 1e-4);
        assert_eq!(background_fade(enter(0.9)), 1.0);
        let closing = |t| Stage::Leave { t, back: true };
        assert_eq!(background_fade(closing(0.0)), 1.0);
        assert_eq!(background_fade(closing(0.4)), 0.0);
        // The screen going under another, or coming back from under it, keeps its own.
        assert_eq!(
            background_fade(Stage::Leave {
                t: 0.5,
                back: false
            }),
            1.0
        );
        assert_eq!(background_fade(Stage::Enter { t: 0.1, back: true }), 1.0);
        assert_eq!(background_fade(Stage::Rest), 1.0);
    }

    #[test]
    fn the_logo_pulses_then_flies() {
        let from = LogoPlace {
            centre: [100.0, 100.0],
            size: 400.0,
            opacity: 1.0,
        };
        let to = LogoPlace {
            centre: [900.0, 500.0],
            size: 160.0,
            opacity: 1.0,
        };
        let flight = LogoFlight::new(from, to, 1000 * MS, 100 * MS, 300 * MS);
        assert_eq!(flight.place(1000 * MS), from);
        let pulse = flight.place(1050 * MS);
        assert_eq!(pulse.centre, from.centre);
        assert!(close(pulse.size, 400.0 * 1.08));
        let mid = flight.place(1250 * MS);
        assert!(mid.centre[0] > 100.0 && mid.centre[0] < 900.0);
        assert!(mid.size < 400.0 && mid.size > 160.0);
        assert!(!flight.is_done(1399 * MS));
        assert!(flight.is_done(1400 * MS));
        assert_eq!(flight.place(1400 * MS), to);
    }

    #[test]
    fn a_flight_without_a_pulse_starts_moving_at_once() {
        let from = LogoPlace {
            centre: [0.0, 0.0],
            size: 100.0,
            opacity: 1.0,
        };
        let to = LogoPlace {
            centre: [100.0, 0.0],
            size: 50.0,
            opacity: 0.0,
        };
        let flight = LogoFlight::new(from, to, 0, 0, 100 * MS);
        assert!(flight.place(10 * MS).centre[0] > 0.0);
        assert_eq!(flight.place(100 * MS), to);
    }

    #[test]
    fn the_results_parts_come_in_and_leave_the_last_card_first() {
        use crate::screen::Stage;
        let enter = |t| Stage::Enter { t, back: false };
        let leave = |t| Stage::Leave { t, back: true };
        let left = results_part(enter(0.0), ResultsPart::Left, 6);
        assert!(left.dx < 0.0 && left.opacity == 0.0);
        assert_eq!(
            results_part(enter(1.0), ResultsPart::Left, 6),
            PartPose::REST
        );
        assert!(results_part(enter(0.1), ResultsPart::Bar, 6).dy > 0.0);
        assert_eq!(
            results_part(Stage::Rest, ResultsPart::Card(3), 6),
            PartPose::REST
        );
        // Leaving, the last card to rise goes first, and all are gone at the end.
        let first = results_part(leave(0.2), ResultsPart::Card(5), 6);
        let last = results_part(leave(0.2), ResultsPart::Card(0), 6);
        assert!(first.opacity < last.opacity);
        for part in [ResultsPart::Left, ResultsPart::Bar, ResultsPart::Card(0)] {
            assert_eq!(results_part(leave(1.0), part, 6).opacity, 0.0);
        }
    }

    #[test]
    fn the_song_select_comes_back_in_after_the_screen_over_it_went() {
        use crate::screen::Stage;
        let back = |t| Stage::Enter { t, back: true };
        assert_eq!(song_select_frame(back(0.0))[0].opacity, 0.0);
        assert!(song_select_card(back(0.2), 0).dx > 0.0);
        assert_eq!(song_select_frame(back(1.0)), [PartPose::REST; 3]);
        assert_eq!(song_select_card(back(1.0), 4), PartPose::REST);
        assert_eq!(song_select_back_background(back(0.0)), 0.0);
        assert!(song_select_back_background(back(0.2)) > 0.0);
        assert_eq!(song_select_back_background(back(1.0)), 1.0);
    }
}
