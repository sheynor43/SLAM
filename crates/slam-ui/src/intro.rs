//! The startup intro (ADR-0256): four cuts, one per word of "Stable. Lazer. Always.
//! Mythical.", each staying as a glowing rift with the main menu behind it; the rifts widen
//! with every word, merge, and the logo lands in its place in the menu. Or, with the intro
//! off, the menu coming out of black. A pure function of time: [`rift_half_width`],
//! [`word_pose`], [`dim`] and the rest, drawn by [`IntroView`]; the sound is a recording made
//! to the same times (`tools/intro-sounds/generate.py`). [`Intro`] is the update thread's
//! state.
//!
//! The lengths are constants of this module rather than theme tokens: the intro is a branded
//! animation, not a transition (ADR-0114).

mod poly;
mod view;

pub use view::{IntroFrame, IntroView};

use crate::anim::{ease_in_cubic, ease_out_cubic, ease_out_quint};

/// How many words, and cuts, there are.
pub const WORDS: usize = 4;
/// The words. Not translated: they are what the name stands for.
pub const WORD_TEXTS: [&str; WORDS] = ["STABLE", "LAZER", "ALWAYS", "MYTHICAL"];
/// When each cut falls and its word appears, in seconds.
pub const CUTS_S: [f32; WORDS] = [0.35, 0.83, 1.31, 1.79];
/// The rifts start to merge.
pub const MERGE_S: f32 = 2.27;
/// The impact: only the menu is left and the logo lands.
pub const IMPACT_S: f32 = 2.53;
/// [`IMPACT_S`] in nanoseconds.
pub const IMPACT_NS: u64 = 2_530_000_000;
/// The logo has settled: from here on the menu draws it.
const HANDOVER_NS: u64 = 2_980_000_000;
/// Length of the whole intro.
pub const LENGTH_NS: u64 = 3_780_000_000;
/// The menu's toolbar slides in from here on (ADR-0178).
pub const REVEAL_NS: u64 = IMPACT_NS;
/// Fade-out after a skip.
pub const SKIP_NS: u64 = 200_000_000;
/// The menu comes out of black this long with the intro off.
pub const FADE_IN_NS: u64 = 1_000_000_000;

/// What plays at the start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IntroKind {
    /// The rifts.
    #[default]
    Rifts,
    /// The intro is off: the menu comes out of black.
    FadeIn,
}

/// The intro's state on the update thread: it starts once a frame shows and may be skipped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Intro {
    kind: IntroKind,
    start_ns: Option<u64>,
    skip_ns: Option<u64>,
}

impl Intro {
    pub const fn new(kind: IntroKind) -> Intro {
        Intro {
            kind,
            start_ns: None,
            skip_ns: None,
        }
    }

    pub fn kind(&self) -> IntroKind {
        self.kind
    }

    fn length_ns(&self) -> u64 {
        match self.kind {
            IntroKind::Rifts => LENGTH_NS,
            IntroKind::FadeIn => FADE_IN_NS,
        }
    }

    /// When the menu takes over, after the start.
    fn reveal_ns(&self) -> u64 {
        match self.kind {
            IntroKind::Rifts => REVEAL_NS,
            IntroKind::FadeIn => 0,
        }
    }

    /// Starts the clock at `now_ns`; later calls do nothing.
    pub fn start(&mut self, now_ns: u64) {
        self.start_ns.get_or_insert(now_ns);
    }

    pub fn is_started(&self) -> bool {
        self.start_ns.is_some()
    }

    /// Fades the rifts out over [`SKIP_NS`] from `now_ns`. Does nothing before the start,
    /// once skipped or once over; the fade out of black is not skipped.
    pub fn skip(&mut self, now_ns: u64) {
        if self.kind == IntroKind::Rifts
            && self.start_ns.is_some()
            && self.skip_ns.is_none()
            && !self.is_done(now_ns)
        {
            self.skip_ns = Some(now_ns);
        }
    }

    pub fn is_skipped(&self) -> bool {
        self.skip_ns.is_some()
    }

    /// When it was skipped.
    pub fn skipped_at(&self) -> Option<u64> {
        self.skip_ns
    }

    /// Whether nothing of the intro shows any more.
    pub fn is_done(&self, now_ns: u64) -> bool {
        let Some(start) = self.start_ns else {
            return false;
        };
        let skipped = self
            .skip_ns
            .is_some_and(|skip| now_ns >= skip.saturating_add(SKIP_NS));
        skipped || now_ns >= start.saturating_add(self.length_ns())
    }

    /// When the menu takes over: its toolbar slides in from here on. At the impact, at a
    /// skip, or at once out of black. `None` before the start.
    pub fn reveal_at(&self) -> Option<u64> {
        let reveal = self.start_ns?.saturating_add(self.reveal_ns());
        Some(self.skip_ns.map_or(reveal, |skip| skip.min(reveal)))
    }

    /// Whether the menu's music may start: from the impact, or once skipped.
    pub fn music_due(&self, now_ns: u64) -> bool {
        self.start_ns
            .is_some_and(|start| self.skip_ns.is_some() || now_ns >= start + self.reveal_ns())
    }

    /// What the draw thread shows at `now_ns`; `None` once over.
    pub fn snapshot(&self, now_ns: u64) -> Option<IntroSnapshot> {
        if self.is_done(now_ns) {
            return None;
        }
        let elapsed_ns = self.start_ns.map_or(0, |s| now_ns.saturating_sub(s));
        let exit = self
            .skip_ns
            .map_or(0.0, |skip| crate::anim::progress(skip, now_ns, SKIP_NS));
        Some(IntroSnapshot {
            kind: self.kind,
            elapsed_ns,
            exit,
            skipped: self.skip_ns.is_some(),
        })
    }
}

/// The intro at one moment, for the draw thread.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IntroSnapshot {
    pub kind: IntroKind,
    /// Since the start.
    pub elapsed_ns: u64,
    /// How far the fade-out after a skip is, 0 ..= 1.
    pub exit: f32,
    /// Skipped: the menu shows its own logo under the fading intro.
    pub skipped: bool,
}

impl IntroSnapshot {
    /// Whether the menu leaves its logo to the intro: until it has landed and settled.
    pub fn hides_menu_logo(&self) -> bool {
        self.kind == IntroKind::Rifts && !self.skipped && self.elapsed_ns < HANDOVER_NS
    }

    /// Whether the menu alone fills the window, so that nothing behind it can be seen: from
    /// the impact, once a skip has faded, or at once out of black.
    pub fn is_opaque(&self) -> bool {
        self.kind == IntroKind::FadeIn || self.elapsed_ns >= IMPACT_NS || self.exit >= 1.0
    }
}

/// How far `t` is through `length` seconds from `from`, 0 ..= 1.
fn part(t: f32, from: f32, length: f32) -> f32 {
    ((t - from) / length).clamp(0.0, 1.0)
}

fn ease_in_out_cubic(t: f32) -> f32 {
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (2.0 - 2.0 * t).powi(3) / 2.0
    }
}

/// The black over the menu out of black, `t` seconds in.
pub fn fade_in_black(t: f32) -> f32 {
    1.0 - ease_in_out_cubic(part(t, 0.0, FADE_IN_NS as f32 / 1e9))
}

/// How dark what the rifts have not opened yet is: darker with every cut.
pub fn dim(t: f32) -> f32 {
    let first = 0.3 * ease_in_out_cubic(part(t, 0.0, 0.25));
    CUTS_S.iter().fold(first, |dim, &cut| {
        dim + 0.14 * ease_out_cubic(part(t, cut, 0.12))
    })
}

/// Where the intro puts things on a window: units of 1/1080 of its shorter side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stage {
    /// Pixels per unit.
    pub unit: f32,
    /// The window in units.
    pub size: [f32; 2],
}

impl Stage {
    pub fn new(width: f32, height: f32) -> Stage {
        let unit = (width.min(height) / 1080.0).max(1e-3);
        Stage {
            unit,
            size: [width / unit, height / unit],
        }
    }

    /// Places follow the width, up to a third wider than 16:9, so that on an ultrawide the
    /// words stay near the middle.
    fn spread(&self) -> [f32; 2] {
        [
            (self.size[0] / 1920.0).min(1.35),
            (self.size[1] / 1080.0).min(1.45),
        ]
    }

    /// The window's diagonal, in units.
    pub fn diagonal(&self) -> f32 {
        self.size[0].hypot(self.size[1])
    }

    /// The point of rift `index` nearest the middle, from the window's middle in units, and
    /// the rift's direction in radians.
    pub fn rift(&self, index: usize) -> ([f32; 2], f32) {
        const RIFTS: [([f32; 2], f32); WORDS] = [
            ([-330.0, 0.0], 1.95),
            ([60.0, 190.0], -0.16),
            ([390.0, -20.0], 1.12),
            ([0.0, -60.0], -0.62),
        ];
        let ([x, y], angle) = RIFTS[index];
        let [sx, sy] = self.spread();
        ([x * sx, y * sy], angle)
    }
}

/// Half the width of rift `index` at `t`, in units of `stage`: a step wider at each cut, then
/// over the whole window at the impact.
pub fn rift_half_width(index: usize, t: f32, stage: &Stage) -> f32 {
    let opened = part(t, CUTS_S[index] + 0.05, 0.17);
    if opened <= 0.0 {
        return 0.0;
    }
    let steps = CUTS_S[index + 1..]
        .iter()
        .fold(15.0 * ease_out_cubic(opened), |width, &cut| {
            width + 13.0 * ease_out_cubic(part(t, cut, 0.17))
        });
    steps + 0.59 * stage.diagonal() * ease_in_cubic(part(t, MERGE_S, IMPACT_S - MERGE_S))
}

/// How a word shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WordPose {
    /// The word's middle from the window's, in units.
    pub centre: [f32; 2],
    /// Height of its capitals and its largest width, in units.
    pub height: f32,
    pub max_width: f32,
    pub scale: f32,
    pub alpha: f32,
    /// White on arrival, 0 ..= 1: only the last word, which has colours of its own.
    pub white: f32,
    /// How far its accent bar has run, 0 ..= 1; the last word has none.
    pub bar: f32,
    /// The next cut chops it: how far its halves are apart, 0 ..= 1.
    pub split: f32,
    /// The last word is drawn into the logo: how far, 0 ..= 1.
    pub drawn_in: f32,
}

/// Word `index` at `t`, or `None` while it does not show.
pub fn word_pose(index: usize, t: f32, stage: &Stage) -> Option<WordPose> {
    struct Place {
        centre: [f32; 2],
        height: f32,
        from: f32,
    }
    const PLACES: [Place; WORDS] = [
        Place {
            centre: [-400.0, -240.0],
            height: 120.0,
            from: -200.0,
        },
        Place {
            centre: [330.0, 180.0],
            height: 190.0,
            from: 260.0,
        },
        Place {
            centre: [-320.0, 230.0],
            height: 150.0,
            from: -220.0,
        },
        Place {
            centre: [0.0, 0.0],
            height: 330.0,
            from: 0.0,
        },
    ];
    let last = index == WORDS - 1;
    let cut = CUTS_S[index];
    let (end, leaving) = if last {
        (IMPACT_S - 0.17, 0.17)
    } else {
        (CUTS_S[index + 1] + 0.02, 0.2)
    };
    if t < cut || t >= end + leaving {
        return None;
    }
    let left = part(t, end, leaving);
    // Held as it was once it starts to leave.
    let t = t.min(end);
    let place = &PLACES[index];
    let arrived = ease_out_quint(part(t, cut, 0.12));
    let [sx, sy] = stage.spread();
    let size = (stage.size[0] / 1920.0).min(1.15);
    let from = if last { 1.9 } else { 1.25 };
    Some(WordPose {
        centre: [
            place.centre[0] * sx + place.from * (1.0 - arrived),
            place.centre[1] * sy,
        ],
        height: place.height * size.max(0.8),
        max_width: if last {
            (1720.0 * size).min(stage.size[0] * 0.9)
        } else {
            1050.0 * size
        },
        scale: (from + (1.0 - from) * arrived) * (1.0 + 0.035 * part(t, cut, 0.74)),
        alpha: part(t, cut, 0.045),
        white: if last { 1.0 - part(t, cut, 0.15) } else { 0.0 },
        bar: if last {
            0.0
        } else {
            ease_out_cubic(part(t, cut + 0.04, 0.18))
        },
        split: if last { 0.0 } else { left },
        drawn_in: if last { left } else { 0.0 },
    })
}

/// The landing logo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LogoPose {
    /// Of the menu's logo.
    pub scale: f32,
    pub alpha: f32,
}

/// The logo at `t`: falling in just before the impact, squashed by it, then settling.
pub fn logo_pose(t: f32) -> LogoPose {
    const FALL_S: f32 = 0.11;
    if t < IMPACT_S {
        let q = part(t, IMPACT_S - FALL_S, FALL_S);
        LogoPose {
            scale: 3.2 + (0.93 - 3.2) * ease_in_cubic(q),
            alpha: q,
        }
    } else {
        let e = t - IMPACT_S;
        LogoPose {
            scale: 1.0 - 0.07 * (-9.0 * e).exp() * (26.0 * e).cos(),
            alpha: 1.0,
        }
    }
}

/// Offset of the whole picture in units: a jolt at every cut, the strongest at the impact.
pub fn shake(t: f32) -> [f32; 2] {
    let mut offset = [0.0; 2];
    let jolts = [
        (CUTS_S[0], 7.0, 0.2),
        (CUTS_S[1], 11.0, 0.2),
        (CUTS_S[2], 15.0, 0.2),
        (CUTS_S[3], 19.0, 0.2),
        (IMPACT_S, 32.0, 0.46),
    ];
    for (at, strength, length) in jolts {
        let e = t - at;
        if (0.0..length).contains(&e) {
            let k = strength * (1.0 - e / length).powi(2);
            offset[0] += (e * 110.0).sin() * k;
            offset[1] += (e * 145.0).cos() * k;
        }
    }
    offset
}

/// White over everything: a blink at every cut, brighter each time, and the impact's flash.
pub fn flash(t: f32) -> f32 {
    let mut white = 0.0f32;
    for (index, &cut) in CUTS_S.iter().enumerate() {
        if t >= cut + 0.025 {
            white += (0.16 + 0.07 * index as f32) * (1.0 - part(t, cut + 0.025, 0.11));
        }
    }
    if t >= IMPACT_S {
        white += 0.8 * (1.0 - part(t, IMPACT_S, 0.22));
    }
    white.min(1.0)
}

/// How many triangles the impact throws.
pub const BURST_TRIANGLES: usize = 40;

/// Triangle `index` of the burst: its direction in radians, how far it flies and its side,
/// both in units, and its turn in radians.
pub fn burst_triangle(index: usize) -> (f32, f32, f32, f32) {
    // The golden angle spreads them evenly without a pattern showing.
    let angle = index as f32 * 2.399_963;
    let vary = |step: usize| (index * step % 17) as f32 / 16.0;
    (
        angle,
        880.0 * (0.3 + vary(7)),
        10.0 + 26.0 * vary(5),
        8.0 * (vary(11) - 0.5),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: u64 = 1_000_000_000;

    fn wide() -> Stage {
        Stage::new(1920.0, 1080.0)
    }

    #[test]
    fn every_cut_brings_its_word_and_the_next_one_takes_it() {
        let stage = wide();
        for (index, cut) in CUTS_S.into_iter().enumerate() {
            assert_eq!(word_pose(index, cut - 0.001, &stage), None);
            let shown = word_pose(index, cut + 0.2, &stage).expect("shown");
            assert_eq!((shown.alpha, shown.split, shown.drawn_in), (1.0, 0.0, 0.0));
        }
        let chopped = word_pose(0, CUTS_S[1] + 0.1, &stage).expect("in halves");
        assert!(chopped.split > 0.0);
        assert_eq!(word_pose(0, CUTS_S[1] + 0.25, &stage), None);
        let drawn = word_pose(3, IMPACT_S - 0.05, &stage).expect("on its way");
        assert!(drawn.drawn_in > 0.5 && drawn.split == 0.0);
        assert_eq!(word_pose(3, IMPACT_S, &stage), None);
    }

    #[test]
    fn the_rifts_widen_with_every_word_and_end_over_the_whole_window() {
        for (w, h) in [
            (1920.0, 1080.0),
            (3840.0, 1080.0),
            (1440.0, 1080.0),
            (1080.0, 1920.0),
        ] {
            let stage = Stage::new(w, h);
            assert_eq!(rift_half_width(1, CUTS_S[1], &stage), 0.0);
            let mut before = 0.0;
            for cut in CUTS_S {
                let now = rift_half_width(0, cut + 0.3, &stage);
                assert!(now > before);
                before = now;
            }
            // Together they hide what was behind before the flash.
            let widest = (0..WORDS)
                .map(|i| rift_half_width(i, IMPACT_S, &stage))
                .fold(0.0, f32::max);
            assert!(widest > stage.diagonal() / 2.0);
        }
    }

    #[test]
    fn places_stay_near_the_middle_of_an_ultrawide_and_inside_a_narrow_window() {
        let ultra = Stage::new(3840.0, 1080.0);
        let word = word_pose(1, CUTS_S[1] + 0.3, &ultra).unwrap();
        assert!(word.centre[0] < 330.0 * 1.36);
        let tall = Stage::new(1080.0, 1920.0);
        let last = word_pose(3, CUTS_S[3] + 0.3, &tall).unwrap();
        assert!(last.max_width <= 1080.0 * 0.9);
    }

    #[test]
    fn the_times_agree() {
        assert_eq!((IMPACT_NS as f64 / 1e9) as f32, IMPACT_S);
        let ordered = [
            CUTS_S[0], CUTS_S[1], CUTS_S[2], CUTS_S[3], MERGE_S, IMPACT_S,
        ];
        assert!(ordered.is_sorted());
        const { assert!(IMPACT_NS < HANDOVER_NS && HANDOVER_NS < LENGTH_NS) };
    }

    #[test]
    fn it_darkens_step_by_step_and_never_fully() {
        let steps: Vec<f32> = [0.0, 0.3, 0.8, 1.25, 1.7, 2.2].map(dim).to_vec();
        assert!(steps.is_sorted() && steps[0] == 0.0);
        assert!(*steps.last().unwrap() < 0.9);
    }

    #[test]
    fn the_logo_settles_at_its_own_size() {
        assert_eq!(logo_pose(IMPACT_S - 0.2).alpha, 0.0);
        assert!(logo_pose(IMPACT_S).scale < 1.0);
        let settled = logo_pose(HANDOVER_NS as f32 / 1e9);
        assert!((settled.scale - 1.0).abs() < 0.002 && settled.alpha == 1.0);
        assert_eq!(shake(3.5), [0.0; 2]);
        assert_eq!(flash(3.5), 0.0);
    }

    #[test]
    fn a_skip_fades_and_ends() {
        let mut intro = Intro::new(IntroKind::Rifts);
        intro.skip(0);
        assert!(!intro.is_skipped(), "nothing to skip before the start");
        intro.start(S);
        intro.start(2 * S);
        assert!(!intro.music_due(S));
        intro.skip(S + 100);
        assert!(intro.music_due(S + 100));
        assert_eq!(intro.reveal_at(), Some(S + 100));
        let half = intro.snapshot(S + 100 + SKIP_NS / 2).unwrap();
        assert!((half.exit - 0.5).abs() < 1e-3 && !half.hides_menu_logo());
        assert_eq!(intro.snapshot(S + 100 + SKIP_NS), None);
    }

    #[test]
    fn the_menu_gets_its_logo_back_once_it_has_landed() {
        let mut intro = Intro::new(IntroKind::Rifts);
        assert!(intro.snapshot(5).unwrap().hides_menu_logo());
        intro.start(0);
        assert!(!intro.snapshot(IMPACT_NS - 1).unwrap().is_opaque());
        let landed = intro.snapshot(IMPACT_NS).unwrap();
        assert!(landed.is_opaque() && landed.hides_menu_logo());
        assert!(!intro.snapshot(HANDOVER_NS).unwrap().hides_menu_logo());
        assert!(intro.is_done(LENGTH_NS));
    }

    #[test]
    fn off_it_comes_out_of_black_in_a_second() {
        let mut intro = Intro::new(IntroKind::FadeIn);
        assert!(!intro.music_due(0));
        intro.start(0);
        assert!(intro.music_due(0));
        assert_eq!(intro.reveal_at(), Some(0));
        intro.skip(10);
        assert!(!intro.is_skipped());
        let snapshot = intro.snapshot(0).unwrap();
        assert!(snapshot.is_opaque() && !snapshot.hides_menu_logo());
        assert_eq!(fade_in_black(0.0), 1.0);
        assert_eq!(fade_in_black(1.0), 0.0);
        assert_eq!(intro.snapshot(FADE_IN_NS), None);
    }
}
