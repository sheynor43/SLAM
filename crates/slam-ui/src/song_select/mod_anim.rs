//! The mod select panel's feedback (ADR-0242): the hover and press of its tiles, presets and
//! buttons fade in and out, a tile's colours change smoothly as it goes on or off, and a
//! toggled tile gives a short pop. A state machine over time, as the footer's
//! (`footer_anim`): the view feeds it each frame's snapshot and reads the amounts back.
//! Without the effects every amount jumps to its target.

use super::mod_select::{
    Flow, MAX_COLUMN_MODS, MAX_COLUMNS, MAX_PRESETS, ModEffect, ModHover, ModSelectSnapshot,
    TileFlags,
};
use crate::anim::{Towards, approach, ease_in_out_cubic, progress};
use crate::theme::{Animations, Theme};

/// The panel's buttons with a hover and a press: the search box, "deselect all", "random
/// mods" and the "save" row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Button {
    Search,
    Deselect,
    Random,
    Save,
    Page,
}

const BUTTONS: usize = 5;

fn button_slot(button: Button) -> usize {
    match button {
        Button::Search => 0,
        Button::Deselect => 1,
        Button::Random => 2,
        Button::Save => 3,
        Button::Page => 4,
    }
}

fn button_of(hover: ModHover) -> Option<Button> {
    match hover {
        ModHover::Search => Some(Button::Search),
        ModHover::Deselect => Some(Button::Deselect),
        ModHover::Random => Some(Button::Random),
        ModHover::SavePreset => Some(Button::Save),
        ModHover::Page => Some(Button::Page),
        _ => None,
    }
}

/// One thing's amounts: how lit by the pointer and how far pressed in, 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Feel {
    pub hover: f32,
    pub press: f32,
}

impl Feel {
    fn step(&mut self, hovered: bool, pressed: bool, step: &dyn Fn(f32) -> f32, theme: &Theme) {
        self.hover = approach(
            self.hover,
            hovered as u32 as f32,
            step(theme.footer_hover_ms),
        );
        let down = pressed as u32 as f32;
        let ms = if down > self.press {
            theme.footer_press_ms
        } else {
            theme.footer_release_ms
        };
        self.press = approach(self.press, down, step(ms));
    }

    /// The scale a pressed thing is drawn at: a little smaller while held.
    pub fn scale(&self) -> f32 {
        1.0 - PRESS_SHRINK * self.press
    }
}

/// Blocks that rise one after another as the panel opens; the later ones rise with the last.
const WAVE_BLOCKS: usize = 8;

/// How much smaller a pressed tile or button is drawn.
const PRESS_SHRINK: f32 = 0.035;
/// How much a toggled tile shrinks at the deepest of its pop.
const POP_SHRINK: f32 = 0.05;
/// How long a toggled tile's pop and the change of its colours take.
const TOGGLE_MS: f32 = 220.0;

/// The effect chips: stars, AR / OD, CS / HP, BPM · length, score.
pub(super) const CHIP_COUNT: usize = 5;
/// The numbers that count: the stars, AR, OD, CS, HP, BPM and length after the mods, and the
/// score multiplier.
const VALUES: usize = 8;
/// The values each chip shows; the first that moves gives the pulse its direction.
const CHIP_VALUES: [[usize; 2]; CHIP_COUNT] = [[0, 0], [1, 2], [3, 4], [5, 6], [7, 7]];

fn values(effect: &ModEffect, multiplier: f64) -> [f64; VALUES] {
    [
        effect.stars[1],
        effect.approach_rate[1],
        effect.overall_difficulty[1],
        effect.circle_size[1],
        effect.drain_rate[1],
        effect.bpm[1],
        effect.length_ms[1],
        multiplier,
    ]
}

/// `effect` with the values after the mods from `at`, and the multiplier: [`values`] back.
fn with_values(effect: &ModEffect, at: impl Fn(usize) -> f64) -> (ModEffect, f64) {
    let mut shown = *effect;
    shown.stars[1] = at(0);
    shown.approach_rate[1] = at(1);
    shown.overall_difficulty[1] = at(2);
    shown.circle_size[1] = at(3);
    shown.drain_rate[1] = at(4);
    shown.bpm[1] = at(5);
    shown.length_ms[1] = at(6);
    (shown, at(7))
}

/// The values before the mods: another beatmap has other ones, and nothing counts then.
fn beatmap_of(effect: &ModEffect) -> [u64; 7] {
    [
        effect.stars[0],
        effect.approach_rate[0],
        effect.overall_difficulty[0],
        effect.circle_size[0],
        effect.drain_rate[0],
        effect.bpm[0],
        effect.length_ms[0],
    ]
    .map(f64::to_bits)
}

/// How far a value still is from its target when it arrives: nothing of it shows any more.
const ARRIVED: [f64; VALUES] = [0.004, 0.04, 0.04, 0.04, 0.04, 0.4, 400.0, 0.004];

/// The numbers' pace: the time in which they go most of their way, as a part of
/// [`Theme::mod_effect_ms`]. A chip grows quicker than its numbers and shrinks slower, so
/// that they never stand out of it.
const PACE: f32 = 0.19;
const GROW_PACE: f32 = 0.11;
const SHRINK_PACE: f32 = 0.24;

/// The part of the way to a target to go in `dt_ms`, at a pace of `pace_ms`. Each frame goes
/// on from what shows, so a target that moves all the time (a slider being dragged) is
/// followed: an animation with a start and an end would begin again every time and stand.
fn part(dt_ms: f32, pace_ms: f32) -> f32 {
    if pace_ms <= 0.0 {
        1.0
    } else {
        1.0 - (-dt_ms / pace_ms).exp()
    }
}

/// Milliseconds since `last_ns`, which becomes `now_ns`; a stall does not count whole.
fn tick(last_ns: &mut u64, now_ns: u64) -> f32 {
    let dt = now_ns.saturating_sub(*last_ns) as f32 / 1.0e6;
    *last_ns = now_ns;
    dt.min(100.0)
}

/// The score multiplier and the values of the effect chips following what the selection makes
/// them, each chip with a short pulse tinted by the direction (ADR-0242). With the animations
/// reduced only the pulse's fade stays.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct EffectRoll {
    shown: [f64; VALUES],
    to: [f64; VALUES],
    last_ns: u64,
    pulse_since: [Option<u64>; CHIP_COUNT],
    harder: [bool; CHIP_COUNT],
    beatmap: Option<[u64; 7]>,
    /// Something was shown yet: the first values stand.
    started: bool,
}

impl EffectRoll {
    /// The time the motion of the chips is measured in, ms; 0: it does not move.
    fn motion_ms(theme: &Theme) -> f32 {
        match theme.animations {
            Animations::Full => theme.mod_effect_ms,
            Animations::Reduced | Animations::Off => 0.0,
        }
    }

    /// The effect and the multiplier as shown at `now_ns`, on the way to `effect` and
    /// `multiplier`; `snap` jumps there (a closed panel). A value not known yet keeps the
    /// one shown until it is. Call once a frame. Does not allocate.
    pub fn update(
        &mut self,
        now_ns: u64,
        effect: &ModEffect,
        multiplier: f64,
        snap: bool,
        theme: &Theme,
    ) -> (ModEffect, f64) {
        let dt = tick(&mut self.last_ns, now_ns);
        let go = f64::from(part(dt, Self::motion_ms(theme) * PACE));
        let beatmap = effect.shown.then(|| beatmap_of(effect));
        let fresh = snap || !self.started || self.beatmap != beatmap;
        self.started = true;
        self.beatmap = beatmap;
        let target = values(effect, multiplier);
        let mut moved = [false; VALUES];
        let mut up = [false; VALUES];
        for i in 0..VALUES {
            let to = target[i];
            if fresh || (self.to[i].is_nan() && !to.is_nan()) {
                (self.shown[i], self.to[i]) = (to, to);
                continue;
            }
            if !to.is_nan() && to != self.to[i] {
                moved[i] = (to - self.to[i]).abs() >= 1.0e-6;
                up[i] = to > self.to[i];
                self.to[i] = to;
            }
            let left = self.to[i] - self.shown[i];
            self.shown[i] = if left.abs() <= ARRIVED[i] || go >= 1.0 {
                self.to[i]
            } else {
                self.shown[i] + left * go
            };
        }
        for (chip, pair) in CHIP_VALUES.iter().enumerate() {
            if fresh {
                self.pulse_since[chip] = None;
            } else if let Some(&i) = pair.iter().find(|&&i| moved[i]) {
                self.pulse_since[chip] = Some(self.pulse_again(chip, now_ns, theme));
                self.harder[chip] = up[i];
            }
        }
        with_values(effect, |i| self.shown[i])
    }

    /// When chip `chip`'s pulse starts for a value that moved at `now_ns`: one still going
    /// goes on, from as bright as it is.
    fn pulse_again(&self, chip: usize, now_ns: u64, theme: &Theme) -> u64 {
        let length = Theme::ns(theme.mod_effect_pulse_ms);
        match self.pulse_since[chip].map(|at| now_ns.saturating_sub(at)) {
            Some(gone) if gone < length => now_ns.saturating_sub(gone.min(length - gone)),
            _ => now_ns,
        }
    }

    /// The effect and the multiplier the numbers count to, as the last
    /// [`EffectRoll::update`] had them.
    pub fn settled(&self, effect: &ModEffect) -> (ModEffect, f64) {
        with_values(effect, |i| self.to[i])
    }

    /// Chip `chip`'s pulse, 0 to 1 and back, and whether it got harder.
    pub fn pulse(&self, chip: usize, now_ns: u64, theme: &Theme) -> (f32, bool) {
        let level = self.pulse_since[chip].map_or(0.0, |at| {
            let t = progress(at, now_ns, Theme::ns(theme.mod_effect_pulse_ms));
            (t * std::f32::consts::PI).sin().max(0.0) * f32::from(t < 1.0)
        });
        (level, self.harder[chip])
    }
}

/// The shape of the effect chips as it follows their texts: each one's width and how much of
/// its value before the mods shows.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct ChipShapes {
    widths: [f32; CHIP_COUNT],
    befores: [f32; CHIP_COUNT],
    last_ns: u64,
    started: bool,
}

impl ChipShapes {
    /// Goes on towards `widths`, each chip's width once its numbers have arrived, whatever
    /// they show on the way: digits are not all as wide, and the chip does not shake with
    /// them. `least` is the width chip `i` cannot go below now, with that much of its value
    /// before shown. Call once a frame.
    pub fn update(
        &mut self,
        now_ns: u64,
        widths: [f32; CHIP_COUNT],
        least: impl Fn(usize, f32) -> f32,
        befores: [bool; CHIP_COUNT],
        snap: bool,
        theme: &Theme,
    ) {
        let dt = tick(&mut self.last_ns, now_ns);
        let motion = EffectRoll::motion_ms(theme);
        let jump = snap || !self.started;
        for i in 0..CHIP_COUNT {
            let before = f32::from(u8::from(befores[i]));
            if jump {
                (self.widths[i], self.befores[i]) = (widths[i], before);
                continue;
            }
            let left = before - self.befores[i];
            self.befores[i] = if left.abs() < 0.01 {
                before
            } else {
                self.befores[i] + left * part(dt, motion * PACE)
            };
            let left = widths[i] - self.widths[i];
            let pace = if left > 0.0 { GROW_PACE } else { SHRINK_PACE };
            self.widths[i] = if left.abs() < 0.1 {
                widths[i]
            } else {
                self.widths[i] + left * part(dt, motion * pace)
            }
            .max(least(i, self.befores[i]));
        }
        self.started = !snap;
    }

    pub fn width(&self, chip: usize) -> f32 {
        self.widths[chip]
    }

    pub fn before(&self, chip: usize) -> f32 {
        self.befores[chip]
    }
}

/// The pages scrolling to the page shown (ADR-0300), and the columns to where the wheel
/// scrolled them.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct PageGlide {
    page: Towards,
    scroll: [f32; MAX_COLUMNS + 1],
    last_ns: u64,
    started: bool,
}

impl PageGlide {
    /// The flow as drawn at `now_ns`: the target `flow` with its page and its columns part of
    /// the way. `snap` jumps there. Call once a frame. Does not allocate.
    pub fn flow(&mut self, now_ns: u64, flow: &Flow, snap: bool, theme: &Theme) -> Flow {
        let page_ns = match theme.animations {
            Animations::Full => Theme::ns(theme.mod_page_ms),
            Animations::Reduced | Animations::Off => 1,
        };
        let dt = tick(&mut self.last_ns, now_ns);
        let go = match theme.animations {
            Animations::Full => part(dt, theme.mod_scroll_ms),
            Animations::Reduced | Animations::Off => 1.0,
        };
        for (shown, &to) in self.scroll.iter_mut().zip(&flow.scroll) {
            let left = to - *shown;
            *shown = if snap || !self.started || left.abs() < 0.3 {
                to
            } else {
                *shown + left * go
            };
        }
        if snap || !self.started {
            self.page = Towards::rest(flow.page, now_ns);
        } else {
            self.page.aim(flow.page, now_ns, page_ns, ease_in_out_cubic);
        }
        self.started = !snap;
        Flow {
            page: self.page.at(now_ns, page_ns, ease_in_out_cubic),
            scroll: self.scroll,
            ..*flow
        }
    }
}

/// The panel's feedback state.
#[derive(Clone, Copy, Debug)]
pub(super) struct ModPanelAnim {
    tiles: [[Feel; MAX_COLUMN_MODS]; MAX_COLUMNS],
    /// How far each tile is on, eased towards its flag.
    on: [[f32; MAX_COLUMN_MODS]; MAX_COLUMNS],
    gears: [[f32; MAX_COLUMN_MODS]; MAX_COLUMNS],
    /// When each tile last went on or off.
    toggled: [[Option<u64>; MAX_COLUMN_MODS]; MAX_COLUMNS],
    presets: [Feel; MAX_PRESETS],
    current: [f32; MAX_PRESETS],
    buttons: [Feel; BUTTONS],
    active: Option<TileFlags>,
    /// When the panel last opened: its blocks rise in one after another from then.
    opened_at: Option<u64>,
    was_open: bool,
    waves: bool,
    now_ns: u64,
    last_ns: Option<u64>,
    effects: bool,
}

impl Default for ModPanelAnim {
    fn default() -> ModPanelAnim {
        ModPanelAnim {
            tiles: [[Feel::default(); MAX_COLUMN_MODS]; MAX_COLUMNS],
            on: [[0.0; MAX_COLUMN_MODS]; MAX_COLUMNS],
            gears: [[0.0; MAX_COLUMN_MODS]; MAX_COLUMNS],
            toggled: [[None; MAX_COLUMN_MODS]; MAX_COLUMNS],
            presets: [Feel::default(); MAX_PRESETS],
            current: [0.0; MAX_PRESETS],
            buttons: [Feel::default(); BUTTONS],
            active: None,
            opened_at: None,
            was_open: false,
            waves: true,
            now_ns: 0,
            last_ns: None,
            effects: true,
        }
    }
}

impl ModPanelAnim {
    /// Advances to `now_ns` towards what `snapshot` shows. Does not allocate.
    pub fn update(&mut self, now_ns: u64, snapshot: &ModSelectSnapshot, theme: &Theme) {
        let dt_ms = self
            .last_ns
            .map_or(0.0, |last| now_ns.saturating_sub(last) as f32 / 1.0e6);
        // A closed panel starts from where it stands when it opens again.
        let snap = !theme.effects || self.last_ns.is_none() || !snapshot.open;
        // The blocks rise in as the panel opens, as the settings' groups do.
        if snapshot.open && !self.was_open {
            self.opened_at = Some(now_ns);
        }
        self.was_open = snapshot.open;
        self.last_ns = Some(now_ns);
        self.now_ns = now_ns;
        self.effects = theme.effects;
        self.waves = theme.effects && theme.animations != crate::theme::Animations::Off;
        let step = |ms: f32| {
            if snap || ms <= 0.0 {
                1.0
            } else {
                (dt_ms / ms).min(1.0)
            }
        };
        let hover = snapshot.hover;
        let pressed = snapshot.pressed;
        for column in 0..MAX_COLUMNS {
            for index in 0..MAX_COLUMN_MODS {
                let on_tile = |h: ModHover| matches!(h, ModHover::Tile(c, i) | ModHover::Gear(c, i) if (c, i) == (column, index));
                self.tiles[column][index].step(on_tile(hover), on_tile(pressed), &step, theme);
                let gear = hover == ModHover::Gear(column, index);
                self.gears[column][index] = approach(
                    self.gears[column][index],
                    gear as u32 as f32,
                    step(theme.footer_hover_ms),
                );
                let on = snapshot.active[column] >> index & 1 != 0;
                if !snap
                    && self
                        .active
                        .is_some_and(|before| (before[column] >> index & 1 != 0) != on)
                {
                    self.toggled[column][index] = Some(now_ns);
                }
                self.on[column][index] =
                    approach(self.on[column][index], on as u32 as f32, step(TOGGLE_MS));
            }
        }
        self.active = Some(snapshot.active);
        for (i, feel) in self.presets.iter_mut().enumerate() {
            feel.step(
                hover == ModHover::Preset(i),
                pressed == ModHover::Preset(i),
                &step,
                theme,
            );
        }
        for (i, level) in self.current.iter_mut().enumerate() {
            let on = snapshot.current_preset == Some(i);
            *level = approach(*level, on as u32 as f32, step(TOGGLE_MS));
        }
        for (slot, feel) in self.buttons.iter_mut().enumerate() {
            let is = |h: ModHover| button_of(h).map(button_slot) == Some(slot);
            feel.step(is(hover), is(pressed), &step, theme);
        }
    }

    /// The panel is not drawn (closed): its next opening rises in again.
    pub fn rest(&mut self) {
        self.was_open = false;
    }

    pub fn tile(&self, column: usize, index: usize) -> Feel {
        self.tiles
            .get(column)
            .and_then(|c| c.get(index))
            .copied()
            .unwrap_or_default()
    }

    /// How far the tile is on, 0 to 1.
    pub fn on(&self, column: usize, index: usize) -> f32 {
        self.on
            .get(column)
            .and_then(|c| c.get(index))
            .copied()
            .unwrap_or(0.0)
    }

    /// How lit the tile's gear is by the pointer.
    pub fn gear(&self, column: usize, index: usize) -> f32 {
        self.gears
            .get(column)
            .and_then(|c| c.get(index))
            .copied()
            .unwrap_or(0.0)
    }

    /// The scale the tile is drawn at: its press and the pop after a toggle.
    pub fn tile_scale(&self, column: usize, index: usize) -> f32 {
        let pop = self
            .toggled
            .get(column)
            .and_then(|c| c.get(index))
            .copied()
            .flatten()
            .filter(|_| self.effects)
            .map_or(0.0, |at| {
                let t = crate::anim::progress(at, self.now_ns, (TOGGLE_MS * 1.0e6) as u64);
                (t * std::f32::consts::PI).sin() * (1.0 - t)
            });
        self.tile(column, index).scale() - POP_SHRINK * pop
    }

    pub fn preset(&self, index: usize) -> Feel {
        self.presets.get(index).copied().unwrap_or_default()
    }

    /// How far the preset is the current one, 0 to 1.
    pub fn current(&self, index: usize) -> f32 {
        self.current.get(index).copied().unwrap_or(0.0)
    }

    /// The `n`th block's rise as the panel opens, one a little after another (`mod_wave_*`): how far below its place it is, in
    /// reference units, and its opacity. Blocks past [`WAVE_BLOCKS`] rise with the last.
    pub fn wave(&self, n: usize, theme: &Theme) -> (f32, f32) {
        let Some(start) = self.opened_at.filter(|_| self.waves) else {
            return (0.0, 1.0);
        };
        let stagger = Theme::ns(theme.mod_wave_stagger_ms);
        let t = crate::anim::progress(
            start + n.min(WAVE_BLOCKS) as u64 * stagger,
            self.now_ns,
            Theme::ns(theme.mod_wave_ms),
        );
        let eased = crate::anim::ease_swift(t);
        ((1.0 - eased) * theme.mod_wave_rise, eased)
    }

    pub fn button(&self, button: Button) -> Feel {
        self.buttons[button_slot(button)]
    }
}

#[cfg(test)]
mod tests {
    use super::super::mod_select::ModSelect;
    use super::*;

    const MS: u64 = 1_000_000;

    fn open() -> ModSelectSnapshot {
        let mut panel = ModSelect::new([
            &["EZ", "NF"],
            &["HR"],
            &[],
            &[],
            &[],
            &[],
            &[],
            &[],
            &[],
            &[],
        ]);
        panel.open();
        panel.snapshot()
    }

    fn effect(stars: f64, ar: f64) -> ModEffect {
        ModEffect {
            shown: true,
            stars: [5.0, stars],
            approach_rate: [9.0, ar],
            overall_difficulty: [8.0, 8.0],
            circle_size: [4.0, 4.0],
            drain_rate: [5.0, 5.0],
            bpm: [180.0, 180.0],
            length_ms: [90_000.0, 90_000.0],
        }
    }

    /// Runs the roll to `effect` for `ms` in 4 ms frames; what it shows then.
    fn run(roll: &mut EffectRoll, now: &mut u64, ms: u64, to: &ModEffect, mult: f64) -> ModEffect {
        let theme = Theme::default();
        let mut shown = *to;
        for _ in 0..ms / 4 {
            *now += 4 * MS;
            (shown, _) = roll.update(*now, to, mult, false, &theme);
        }
        shown
    }

    #[test]
    fn the_effect_follows_to_new_values_and_goes_on_from_the_shown_one() {
        let theme = Theme::default();
        let mut roll = EffectRoll::default();
        let mut now = MS;
        roll.update(now, &effect(5.0, 9.0), 1.0, false, &theme);
        let early = run(&mut roll, &mut now, 20, &effect(7.0, 10.0), 1.06);
        let mid = run(&mut roll, &mut now, 60, &effect(7.0, 10.0), 1.06);
        assert!(early.stars[1] > 5.0 && early.stars[1] < mid.stars[1]);
        assert!(mid.stars[1] < 7.0, "{}", mid.stars[1]);
        assert!(roll.pulse(0, now, &theme).0 > 0.0 && roll.pulse(0, now, &theme).1);
        // Another change on the way goes on from what shows.
        let turn = run(&mut roll, &mut now, 4, &effect(4.0, 9.0), 1.0);
        assert!((turn.stars[1] - mid.stars[1]).abs() < 0.2);
        assert!(!roll.pulse(0, now, &theme).1);
        let done = run(&mut roll, &mut now, 900, &effect(4.0, 9.0), 1.0);
        assert_eq!((done.stars[1], done.approach_rate[1]), (4.0, 9.0));
        // A rating still being calculated keeps the shown one.
        let waiting = run(&mut roll, &mut now, 8, &effect(f64::NAN, 9.0), 1.0);
        assert_eq!(waiting.stars[1], 4.0);
        // Another beatmap shows at once.
        let mut other = effect(2.0, 5.0);
        other.stars[0] = 2.0;
        let at_once = run(&mut roll, &mut now, 4, &other, 1.0);
        assert_eq!(at_once.stars[1], 2.0);
    }

    #[test]
    fn the_numbers_keep_up_with_a_slider_being_dragged() {
        let theme = Theme::default();
        let mut roll = EffectRoll::default();
        let mut now = MS;
        roll.update(now, &effect(5.0, 9.0), 1.0, false, &theme);
        // A new target every frame, for half a second.
        let mut last = 5.0;
        for i in 1..=125 {
            let to = 5.0 + 0.02 * f64::from(i);
            let shown = run(&mut roll, &mut now, 4, &effect(to, 9.0), 1.0).stars[1];
            assert!(shown > last || i < 3, "stands at {shown}");
            assert!(to - shown < 0.5, "{shown} far behind {to}");
            last = shown;
            // The pulse stays lit: it does not start again from dark.
            if i > 60 {
                assert!(roll.pulse(0, now, &theme).0 > 0.5);
            }
        }
    }

    #[test]
    fn a_chip_grows_ahead_of_its_numbers_and_shrinks_after_them() {
        let theme = Theme::default();
        let mut shapes = ChipShapes::default();
        let mut now = MS;
        // The text takes 60 to 100, its digits shaking it by 3 either way.
        let mut text = 60.0_f32;
        let mut step = |to: f32, frame: u32| {
            now += 4 * MS;
            text += (to - text) * part(4.0, theme.mod_effect_ms * PACE);
            let shaken = text + if frame.is_multiple_of(2) { 3.0 } else { -3.0 };
            shapes.update(
                now,
                [to + 20.0; CHIP_COUNT],
                |_, _| shaken + 8.0,
                [false; CHIP_COUNT],
                false,
                &theme,
            );
            (shapes.width(1), shaken)
        };
        let (mut last, _) = step(60.0, 0);
        assert_eq!(last, 80.0);
        for (to, sign) in [(100.0, 1.0), (60.0, -1.0)] {
            for frame in 0..250 {
                let (width, shaken) = step(to, frame);
                assert!(width >= shaken + 8.0, "{width} holds {shaken}");
                let moved = (width - last) * sign;
                assert!((0.0..4.0).contains(&moved), "{last} to {width}");
                last = width;
            }
            assert_eq!(last, to + 20.0);
        }
    }

    #[test]
    fn a_column_glides_to_where_the_wheel_scrolled_it() {
        let theme = Theme::default();
        let mut glide = PageGlide::default();
        let mut flow = Flow::default();
        glide.flow(MS, &flow, false, &theme);
        flow.scroll[3] = 80.0;
        let mut last = 0.0;
        for i in 1..=150 {
            // One more notch on the way.
            if i == 10 {
                flow.scroll[3] = 160.0;
            }
            let shown = glide.flow(MS + i * 4 * MS, &flow, false, &theme).scroll[3];
            assert!(shown >= last && shown - last < 20.0, "{last} to {shown}");
            last = shown;
        }
        assert_eq!(last, 160.0);
        // Closed and opened again it stands.
        flow.scroll[3] = 0.0;
        assert_eq!(glide.flow(MS, &flow, true, &theme).scroll[3], 0.0);
    }

    #[test]
    fn the_settled_effect_is_where_the_numbers_go() {
        let theme = Theme::default();
        let mut roll = EffectRoll::default();
        roll.update(0, &effect(5.0, 9.0), 1.0, false, &theme);
        let target = effect(7.0, 10.0);
        let (shown, _) = roll.update(MS, &target, 1.06, false, &theme);
        assert!(shown.stars[1] < 5.2, "on its way");
        let (settled, multiplier) = roll.settled(&target);
        assert_eq!((settled.stars[1], multiplier), (7.0, 1.06));
        assert_eq!(settled.approach_rate[1], 10.0);
        // Stars not known yet: the ones shown stay, and so does their width.
        let waiting = effect(f64::NAN, 10.0);
        roll.update(2 * MS, &waiting, 1.06, false, &theme);
        assert_eq!(roll.settled(&waiting).0.stars[1], 7.0);
    }

    #[test]
    fn the_effect_does_not_count_with_reduced_or_no_animations() {
        for mode in [Animations::Reduced, Animations::Off] {
            let theme = Theme::default().with_animations(mode, 1.0);
            let mut roll = EffectRoll::default();
            roll.update(0, &effect(5.0, 9.0), 1.0, false, &theme);
            let (shown, multiplier) = roll.update(MS, &effect(7.0, 10.0), 1.06, false, &theme);
            assert_eq!(shown.stars[1], 7.0, "{mode:?}");
            assert_eq!(multiplier, 1.06);
            // Reduced keeps the pulse's short fade; off has none.
            assert_eq!(
                roll.pulse(0, 20 * MS, &theme).0 > 0.0,
                mode == Animations::Reduced
            );
        }
    }

    #[test]
    fn hover_and_toggle_ease_and_a_toggle_pops() {
        let theme = Theme::default();
        let mut anim = ModPanelAnim::default();
        let mut snap = open();
        anim.update(0, &snap, &theme);
        snap.hover = ModHover::Tile(0, 1);
        anim.update(10 * MS, &snap, &theme);
        let half = anim.tile(0, 1).hover;
        assert!(half > 0.0 && half < 1.0, "{half}");
        anim.update(1_000 * MS, &snap, &theme);
        assert_eq!(anim.tile(0, 1).hover, 1.0);
        // On: the colours change over a while, the tile pops and comes back.
        snap.active[0] = 0b10;
        anim.update(1_001 * MS, &snap, &theme);
        anim.update(1_100 * MS, &snap, &theme);
        let on = anim.on(0, 1);
        assert!(on > 0.0 && on < 1.0, "{on}");
        assert!(anim.tile_scale(0, 1) < 1.0);
        anim.update(2_000 * MS, &snap, &theme);
        assert_eq!(anim.on(0, 1), 1.0);
        assert_eq!(anim.tile_scale(0, 1), 1.0);
        // A held button shrinks.
        snap.pressed = ModHover::Random;
        anim.update(2_100 * MS, &snap, &theme);
        assert!(anim.button(Button::Random).scale() < 1.0);
    }

    #[test]
    fn the_blocks_rise_in_one_after_another_as_the_panel_opens() {
        let theme = Theme::default();
        let mut anim = ModPanelAnim::default();
        let mut snap = open();
        snap.open = false;
        anim.update(0, &snap, &theme);
        assert_eq!(anim.wave(0, &theme), (0.0, 1.0));
        snap.open = true;
        anim.update(MS, &snap, &theme);
        anim.update(121 * MS, &snap, &theme);
        let (first_dy, first_alpha) = anim.wave(0, &theme);
        let (later_dy, later_alpha) = anim.wave(3, &theme);
        assert!(first_alpha > later_alpha, "{first_alpha} {later_alpha}");
        assert!(later_dy > first_dy && later_dy > 0.0);
        anim.update(2_000 * MS, &snap, &theme);
        assert_eq!(anim.wave(3, &theme), (0.0, 1.0));
    }

    #[test]
    fn without_effects_everything_stands_at_its_target() {
        let theme = Theme {
            effects: false,
            ..Theme::default()
        };
        let mut anim = ModPanelAnim::default();
        let mut snap = open();
        anim.update(0, &snap, &theme);
        snap.hover = ModHover::Preset(0);
        snap.active[1] = 1;
        anim.update(MS, &snap, &theme);
        assert_eq!(anim.preset(0).hover, 1.0);
        assert_eq!(anim.on(1, 0), 1.0);
        assert_eq!(anim.tile_scale(1, 0), 1.0);
    }
}
