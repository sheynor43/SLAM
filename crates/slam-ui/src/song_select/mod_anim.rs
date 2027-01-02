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

/// The score multiplier and the values of the effect chips counting from what they showed to
/// what the selection makes them, each chip with a short pulse tinted by the direction
/// (ADR-0242). With the animations reduced only the pulse's fade stays.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct EffectRoll {
    from: [f64; VALUES],
    to: [f64; VALUES],
    since: [u64; VALUES],
    pulse_since: [Option<u64>; CHIP_COUNT],
    harder: [bool; CHIP_COUNT],
    beatmap: Option<[u64; 7]>,
}

impl EffectRoll {
    fn value(&self, i: usize, now_ns: u64, duration_ns: u64) -> f64 {
        let t = f64::from(ease_in_out_cubic(progress(
            self.since[i],
            now_ns,
            duration_ns,
        )));
        self.from[i] + (self.to[i] - self.from[i]) * t
    }

    fn count_ns(theme: &Theme) -> u64 {
        match theme.animations {
            Animations::Full => Theme::ns(theme.mod_effect_ms),
            Animations::Reduced | Animations::Off => 0,
        }
    }

    /// The effect and the multiplier as shown at `now_ns`, on the way to `effect` and
    /// `multiplier`; `snap` jumps there (a closed panel). A value not known yet keeps the
    /// one shown until it is. Does not allocate.
    pub fn update(
        &mut self,
        now_ns: u64,
        effect: &ModEffect,
        multiplier: f64,
        snap: bool,
        theme: &Theme,
    ) -> (ModEffect, f64) {
        let duration = Self::count_ns(theme);
        let beatmap = effect.shown.then(|| beatmap_of(effect));
        let fresh = snap || self.beatmap != beatmap;
        self.beatmap = beatmap;
        let target = values(effect, multiplier);
        let mut moved = [false; VALUES];
        let mut up = [false; VALUES];
        for i in 0..VALUES {
            let to = target[i];
            if fresh {
                (self.from[i], self.to[i], self.since[i]) = (to, to, now_ns);
            } else if to.is_nan() || to == self.to[i] {
                continue;
            } else if self.to[i].is_nan() {
                (self.from[i], self.to[i], self.since[i]) = (to, to, now_ns);
            } else {
                moved[i] = (to - self.to[i]).abs() >= 1.0e-6;
                up[i] = to > self.to[i];
                self.from[i] = self.value(i, now_ns, duration);
                self.to[i] = to;
                self.since[i] = now_ns;
            }
        }
        for (chip, pair) in CHIP_VALUES.iter().enumerate() {
            if fresh {
                self.pulse_since[chip] = None;
            } else if let Some(&i) = pair.iter().find(|&&i| moved[i]) {
                self.pulse_since[chip] = Some(now_ns);
                self.harder[chip] = up[i];
            }
        }
        with_values(effect, |i| self.value(i, now_ns, duration))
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

/// The eased shape of the effect chips: each one's width and how much of its value before
/// the mods shows.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct ChipShapes {
    width: [Towards; CHIP_COUNT],
    before: [Towards; CHIP_COUNT],
    widths: [f32; CHIP_COUNT],
    befores: [f32; CHIP_COUNT],
    started: bool,
}

impl ChipShapes {
    /// Aims each chip at `widths`, its width once its numbers have counted to the end: aimed
    /// at the numbers on their way, it would start over every frame and only grow after
    /// them. `least` is the width chip `i`'s texts take now, with that much of its value
    /// before shown: a chip is never narrower.
    pub fn update(
        &mut self,
        now_ns: u64,
        widths: [f32; CHIP_COUNT],
        least: impl Fn(usize, f32) -> f32,
        befores: [bool; CHIP_COUNT],
        snap: bool,
        theme: &Theme,
    ) {
        let fade = Theme::ns(theme.mod_effect_ms);
        let grow = EffectRoll::count_ns(theme).max(1);
        for i in 0..CHIP_COUNT {
            let before = f32::from(u8::from(befores[i]));
            if snap || !self.started {
                self.width[i] = Towards::rest(widths[i], now_ns);
                self.before[i] = Towards::rest(before, now_ns);
            } else {
                self.width[i].aim(widths[i], now_ns, grow, ease_in_out_cubic);
                self.before[i].aim(before, now_ns, fade, ease_in_out_cubic);
            }
            self.befores[i] = self.before[i].at(now_ns, fade, ease_in_out_cubic);
            self.widths[i] = self.width[i]
                .at(now_ns, grow, ease_in_out_cubic)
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

/// The settings under a tile opening and closing: their height grows and shrinks and their
/// rows fade, and the column's scroll that the closing moves follows (ADR-0242). One tile's
/// settings may still close while another's open.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Accordion {
    open: Option<(usize, usize)>,
    height: Towards,
    fade: Towards,
    closing: Option<(usize, usize)>,
    closing_height: Towards,
    closing_fade: Towards,
    scroll: [Towards; MAX_COLUMNS + 1],
    /// The pages scrolling to the page shown (ADR-0300).
    page: Towards,
    since_ns: u64,
    started: bool,
}

impl Accordion {
    /// The flow as drawn at `now_ns`: the target `flow` with the settings part of the way.
    /// `snap` jumps there. Does not allocate.
    pub fn flow(&mut self, now_ns: u64, flow: &Flow, snap: bool, theme: &Theme) -> Flow {
        let fade_ns = Theme::ns(theme.mod_settings_ms);
        let move_ns = match theme.animations {
            Animations::Full => fade_ns,
            Animations::Reduced | Animations::Off => 1,
        };
        let ease = ease_in_out_cubic;
        let target = flow.settings.map(|(c, i, h)| ((c, i), h));
        let fresh = snap || !self.started;
        if fresh {
            self.open = target.map(|t| t.0);
            self.height = Towards::rest(target.map_or(0.0, |t| t.1), now_ns);
            self.fade = Towards::rest(1.0, now_ns);
            self.closing = None;
            self.since_ns = 0;
        } else if target.map(|t| t.0) != self.open {
            let shown = self.height.at(now_ns, move_ns, ease);
            let lit = self.fade.at(now_ns, fade_ns, ease);
            let next = target.map(|t| t.0);
            // Back to the tile that is still closing: it opens from where it is.
            let (from, lit_from) = if next.is_some() && next == self.closing {
                (
                    self.closing_height.at(now_ns, move_ns, ease),
                    self.closing_fade.at(now_ns, fade_ns, ease),
                )
            } else {
                (0.0, 0.0)
            };
            if let Some(open) = self.open {
                self.closing = Some(open);
                self.closing_height = Towards::rest(shown, now_ns);
                self.closing_height.aim(0.0, now_ns, move_ns, ease);
                self.closing_fade = Towards::rest(lit, now_ns);
                self.closing_fade.aim(0.0, now_ns, fade_ns, ease);
            } else if next == self.closing {
                self.closing = None;
            }
            self.open = next;
            self.height = Towards::rest(from, now_ns);
            self.height
                .aim(target.map_or(0.0, |t| t.1), now_ns, move_ns, ease);
            self.fade = Towards::rest(lit_from, now_ns);
            self.fade.aim(1.0, now_ns, fade_ns, ease);
            self.since_ns = now_ns;
        } else if let Some((_, h)) = target {
            self.height.aim(h, now_ns, move_ns, ease);
        }
        let moving = !fresh && now_ns.saturating_sub(self.since_ns) < move_ns && self.since_ns > 0;
        let mut out = *flow;
        let page_ns = match theme.animations {
            Animations::Full => Theme::ns(theme.mod_page_ms),
            Animations::Reduced | Animations::Off => 1,
        };
        if fresh {
            self.page = Towards::rest(flow.page, now_ns);
        } else {
            self.page.aim(flow.page, now_ns, page_ns, ease);
        }
        out.page = self.page.at(now_ns, page_ns, ease);
        for (i, scroll) in self.scroll.iter_mut().enumerate() {
            let to = flow.scroll[i];
            if moving {
                scroll.aim(to, now_ns, move_ns, ease);
                out.scroll[i] = scroll.at(now_ns, move_ns, ease);
            } else {
                *scroll = Towards::rest(to, now_ns);
            }
        }
        out.settings = self
            .open
            .map(|(c, i)| (c, i, self.height.at(now_ns, move_ns, ease)));
        out.closing = None;
        if let Some((c, i)) = self.closing {
            let left = self.closing_height.at(now_ns, move_ns, ease);
            if left > 0.0 {
                out.closing = Some((c, i, left));
            } else {
                self.closing = None;
            }
        }
        self.started = !snap;
        out
    }

    /// How much the rows under `tile` show, 0 to 1.
    pub fn fade(&self, tile: (usize, usize), now_ns: u64, theme: &Theme) -> f32 {
        let fade_ns = Theme::ns(theme.mod_settings_ms);
        if self.open == Some(tile) {
            self.fade.at(now_ns, fade_ns, ease_in_out_cubic)
        } else if self.closing == Some(tile) {
            self.closing_fade.at(now_ns, fade_ns, ease_in_out_cubic)
        } else {
            0.0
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

    #[test]
    fn the_effect_counts_to_new_values_and_goes_on_from_the_shown_one() {
        let theme = Theme::default();
        let mut roll = EffectRoll::default();
        let d = Theme::ns(theme.mod_effect_ms);
        roll.update(0, &effect(5.0, 9.0), 1.0, false, &theme);
        roll.update(MS, &effect(7.0, 10.0), 1.06, false, &theme);
        let (early, _) = roll.update(MS + d / 10, &effect(7.0, 10.0), 1.06, false, &theme);
        let (mid, multiplier) = roll.update(MS + d / 2, &effect(7.0, 10.0), 1.06, false, &theme);
        // Slow at first, half way at half the time.
        assert!(early.stars[1] - 5.0 < 0.1, "{}", early.stars[1]);
        assert!((mid.stars[1] - 6.0).abs() < 1e-3);
        assert!((multiplier - 1.03).abs() < 1e-3);
        assert!(roll.pulse(0, MS + d / 3, &theme).0 > 0.0);
        assert!(roll.pulse(0, MS + d / 3, &theme).1, "harder");
        assert_eq!(roll.pulse(2, MS + d / 3, &theme).0, 0.0, "nothing moved");
        // Changed again half way: it goes on from the shown value, easier now.
        let (turn, _) = roll.update(MS + d / 2, &effect(4.0, 9.0), 1.0, false, &theme);
        assert!((turn.stars[1] - mid.stars[1]).abs() < 1e-6);
        assert!(!roll.pulse(0, MS + d, &theme).1);
        let (done, _) = roll.update(MS + 2 * d, &effect(4.0, 9.0), 1.0, false, &theme);
        assert_eq!(done.stars[1], 4.0);
        // A rating still being calculated keeps the shown one.
        let (waiting, _) = roll.update(MS + 3 * d, &effect(f64::NAN, 9.0), 1.0, false, &theme);
        assert_eq!(waiting.stars[1], 4.0);
        // Another beatmap shows at once.
        let mut other = effect(2.0, 5.0);
        other.stars[0] = 2.0;
        let (at_once, _) = roll.update(MS + 4 * d, &other, 1.0, false, &theme);
        assert_eq!(at_once.stars[1], 2.0);
    }

    #[test]
    fn a_chip_grows_while_its_numbers_count_and_always_holds_them() {
        let theme = Theme::default();
        let d = Theme::ns(theme.mod_effect_ms);
        let mut shapes = ChipShapes::default();
        // The texts go from 60 to 100 wide in steps, as digits come in.
        let text = |t: u64| 60.0 + (40.0 * t as f32 / d as f32).min(40.0).floor();
        let mut step = |t: u64, to: f32, text: f32| {
            shapes.update(
                MS + t,
                [to; CHIP_COUNT],
                |_, _| text,
                [false; CHIP_COUNT],
                false,
                &theme,
            );
            shapes.width(1)
        };
        assert_eq!(step(0, 60.0, 60.0), 60.0);
        let mut last = 60.0;
        for t in (0..=d).step_by((d / 50) as usize) {
            let width = step(t, 100.0, text(t));
            assert!(width >= text(t), "{width} holds {} at {t}", text(t));
            assert!(width >= last, "{last} to {width} at {t}");
            last = width;
        }
        // It arrives with the numbers, not as long after them.
        assert_eq!(step(d, 100.0, 100.0), 100.0);
        // Back: it shrinks, no narrower than what is still shown.
        assert_eq!(step(d, 60.0, 100.0), 100.0);
        assert_eq!(step(d + d / 2, 60.0, 90.0), 90.0);
        assert_eq!(step(2 * d, 60.0, 60.0), 60.0);
    }

    #[test]
    fn the_settled_effect_is_where_the_numbers_go() {
        let theme = Theme::default();
        let mut roll = EffectRoll::default();
        roll.update(0, &effect(5.0, 9.0), 1.0, false, &theme);
        let target = effect(7.0, 10.0);
        let (shown, _) = roll.update(MS, &target, 1.06, false, &theme);
        assert_eq!(shown.stars[1], 5.0);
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

    fn with_settings(tile: Option<(usize, usize)>) -> Flow {
        Flow {
            settings: tile.map(|(c, i)| (c, i, 100.0)),
            ..Flow::default()
        }
    }

    #[test]
    fn the_settings_grow_shrink_and_swap_without_jumping() {
        let theme = Theme::default();
        let d = Theme::ns(theme.mod_settings_ms);
        let mut a = Accordion::default();
        a.flow(0, &with_settings(None), false, &theme);
        let start = a.flow(MS, &with_settings(Some((0, 1))), false, &theme);
        assert_eq!(start.settings, Some((0, 1, 0.0)));
        let mid = a.flow(MS + d / 2, &with_settings(Some((0, 1))), false, &theme);
        let grown = mid.settings.unwrap().2;
        assert!(grown > 40.0 && grown < 60.0, "{grown}");
        assert!(a.fade((0, 1), MS + d / 2, &theme) < 1.0);
        // Another tile's open while this one's are still growing: both move.
        let swap = a.flow(MS + d / 2, &with_settings(Some((2, 0))), false, &theme);
        assert_eq!(swap.closing, Some((0, 1, grown)));
        assert_eq!(swap.settings, Some((2, 0, 0.0)));
        let done = a.flow(2 * d, &with_settings(Some((2, 0))), false, &theme);
        assert_eq!((done.settings, done.closing), (Some((2, 0, 100.0)), None));
        // Closing shrinks, and the scroll the closing clamps follows.
        let mut before = with_settings(Some((2, 0)));
        before.scroll[2] = 80.0;
        a.flow(3 * d, &before, false, &theme);
        a.flow(3 * d + MS, &with_settings(None), false, &theme);
        let closing = a.flow(3 * d + d / 2, &with_settings(None), false, &theme);
        assert!(closing.closing.is_some_and(|c| c.2 > 0.0 && c.2 < 100.0));
        assert!(closing.scroll[2] > 0.0 && closing.scroll[2] < 80.0);
        let end = a.flow(5 * d, &with_settings(None), false, &theme);
        assert_eq!(
            (end.settings, end.closing, end.scroll[2]),
            (None, None, 0.0)
        );
    }

    #[test]
    fn reduced_settings_stand_at_once_and_only_fade() {
        let theme = Theme::default().with_animations(Animations::Reduced, 1.0);
        let mut a = Accordion::default();
        a.flow(0, &with_settings(None), false, &theme);
        a.flow(MS, &with_settings(Some((0, 0))), false, &theme);
        let flow = a.flow(2 * MS, &with_settings(Some((0, 0))), false, &theme);
        assert_eq!(flow.settings, Some((0, 0, 100.0)));
        let fade = a.fade((0, 0), 2 * MS, &theme);
        assert!(fade > 0.0 && fade < 1.0, "{fade}");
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
