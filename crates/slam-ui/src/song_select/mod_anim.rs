//! The mod select panel's feedback (ADR-0242): the hover and press of its tiles, presets and
//! buttons fade in and out, a tile's colours change smoothly as it goes on or off, and a
//! toggled tile gives a short pop. A state machine over time, as the footer's
//! (`footer_anim`): the view feeds it each frame's snapshot and reads the amounts back.
//! Without the effects every amount jumps to its target.

use super::mod_select::{
    MAX_COLUMN_MODS, MAX_COLUMNS, MAX_PRESETS, ModHover, ModSelectSnapshot, TileFlags,
};
use crate::theme::Theme;

/// The panel's buttons with a hover and a press: the search box, "deselect all", "random
/// mods" and the "save" row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Button {
    Search,
    Deselect,
    Random,
    Save,
}

const BUTTONS: usize = 4;

fn button_slot(button: Button) -> usize {
    match button {
        Button::Search => 0,
        Button::Deselect => 1,
        Button::Random => 2,
        Button::Save => 3,
    }
}

fn button_of(hover: ModHover) -> Option<Button> {
    match hover {
        ModHover::Search => Some(Button::Search),
        ModHover::Deselect => Some(Button::Deselect),
        ModHover::Random => Some(Button::Random),
        ModHover::SavePreset => Some(Button::Save),
        _ => None,
    }
}

/// Moves `value` towards `target` by `step` at most.
fn approach(value: f32, target: f32, step: f32) -> f32 {
    if value < target {
        (value + step).min(target)
    } else {
        (value - step).max(target)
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

    /// The `n`th block's rise as the panel opens, as the settings' groups rise but quicker
    /// (`mod_wave_*`, the height of `settings_wave_rise`): how far below its place it is, in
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
        (
            (1.0 - crate::anim::ease_out_back(t)) * theme.settings_wave_rise,
            crate::anim::ease_out_cubic(t),
        )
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
        let mut panel = ModSelect::new([&["EZ", "NF"], &["HR"], &[], &[], &[]]);
        panel.open();
        panel.snapshot()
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
        anim.update(21 * MS, &snap, &theme);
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
