//! Settings of the Fun mods that came with the second page of the mod panel (ADR-0300).

use slam_formats::osr::SettingValue;

use crate::beatmap::Beatmap;
use crate::objects::{NestedKind, OsuHitObjectKind};

use super::setting::{
    set_bindable_double, set_bindable_double_by, set_bindable_float, set_bindable_float_step,
    set_bindable_int, to_enum, to_f64, to_i32,
};

fn store<T>(slot: &mut T, new: Option<T>) -> bool {
    match new {
        Some(v) => {
            *slot = v;
            true
        }
        None => false,
    }
}

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModApproachDifferent.cs
/// `Scale` of Approach Different: default, minimum, maximum.
pub(super) const APPROACH_SCALE: (f32, f32, f32) = (4.0, 1.5, 10.0);
/// `Precision = 0.1` of `Scale`, as decimal places.
pub(super) const APPROACH_SCALE_DECIMALS: u32 = 1;

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModApproachDifferent.cs (AnimationStyle)
/// How Approach Different's approach circles shrink (lazer's `AnimationStyle`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AnimationStyle {
    /// No easing.
    Linear,
    /// `Easing.InBack`: it grows a little, then falls in.
    #[default]
    Gravity,
    /// `Easing.InOutCubic`.
    InOut1,
    /// `Easing.InOutQuint`.
    InOut2,
    /// `Easing.In` (quadratic).
    Accelerate1,
    /// `Easing.InCubic`.
    Accelerate2,
    /// `Easing.InQuint`.
    Accelerate3,
    /// `Easing.Out` (quadratic).
    Decelerate1,
    /// `Easing.OutCubic`.
    Decelerate2,
    /// `Easing.OutQuint`.
    Decelerate3,
    /// A value without a name, which a score block can carry: lazer throws on it when the
    /// circle is drawn; here the approach circle shrinks linearly.
    Undefined(i32),
}

/// The members of `AnimationStyle` as `Enum.Parse` sees them.
pub(super) const ANIMATION_STYLE_NAMES: [(&str, i32); 10] = [
    ("Linear", 0),
    ("Gravity", 1),
    ("InOut1", 2),
    ("InOut2", 3),
    ("Accelerate1", 4),
    ("Accelerate2", 5),
    ("Accelerate3", 6),
    ("Decelerate1", 7),
    ("Decelerate2", 8),
    ("Decelerate3", 9),
];

impl AnimationStyle {
    /// The enum of a raw value.
    pub fn from_raw(value: i32) -> AnimationStyle {
        use AnimationStyle::*;
        match value {
            0 => Linear,
            1 => Gravity,
            2 => InOut1,
            3 => InOut2,
            4 => Accelerate1,
            5 => Accelerate2,
            6 => Accelerate3,
            7 => Decelerate1,
            8 => Decelerate2,
            9 => Decelerate3,
            v => Undefined(v),
        }
    }

    /// The raw value, as lazer writes it into a score block.
    pub fn raw(self) -> i32 {
        use AnimationStyle::*;
        match self {
            Linear => 0,
            Gravity => 1,
            InOut1 => 2,
            InOut2 => 3,
            Accelerate1 => 4,
            Accelerate2 => 5,
            Accelerate3 => 6,
            Decelerate1 => 7,
            Decelerate2 => 8,
            Decelerate3 => 9,
            Undefined(v) => v,
        }
    }
}

/// Settings of Approach Different.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ApproachDifferentSettings {
    /// `scale`: the approach circle's size at the start of the preempt, in circle sizes.
    pub scale: f32,
    /// `style`: how it shrinks to the circle.
    pub style: AnimationStyle,
}

impl Default for ApproachDifferentSettings {
    fn default() -> ApproachDifferentSettings {
        ApproachDifferentSettings {
            scale: APPROACH_SCALE.0,
            style: AnimationStyle::default(),
        }
    }
}

// Ported from osu-framework 2026.1117.0: osu.Framework/Bindables/BindableNumber.cs (IsDefault)
fn is_default(value: f64, default: f64, precision: f64) -> bool {
    (value - default).abs() <= precision / 2.0
}

impl ApproachDifferentSettings {
    /// [`super::Mod::set_setting`] for Approach Different.
    pub(super) fn set(&mut self, key: &str, value: &SettingValue) -> bool {
        match key {
            // `Convert.ChangeType` to `float` narrows the double.
            "scale" => store(
                &mut self.scale,
                to_f64(value).and_then(|v| {
                    set_bindable_float(
                        v as f32,
                        APPROACH_SCALE.1,
                        APPROACH_SCALE.2,
                        APPROACH_SCALE_DECIMALS,
                    )
                }),
            ),
            "style" => store(
                &mut self.style,
                to_enum(value, &ANIMATION_STYLE_NAMES).map(AnimationStyle::from_raw),
            ),
            _ => false,
        }
    }

    /// The settings off their defaults, in lazer's declaration order.
    pub(super) fn push_settings(&self, push: &mut dyn FnMut(&str, SettingValue)) {
        if !is_default(
            f64::from(self.scale),
            f64::from(APPROACH_SCALE.0),
            f64::from(0.1f32),
        ) {
            push(
                "scale",
                SettingValue::Float(super::float_setting(self.scale)),
            );
        }
        if self.style != AnimationStyle::default() {
            push("style", SettingValue::Int(i64::from(self.style.raw())));
        }
    }
}

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModNoScope.cs (HiddenComboCount)
/// `HiddenComboCount` of No Scope: default, minimum, maximum.
pub(super) const HIDDEN_COMBO_COUNT: (i32, i32, i32) = (10, 0, 50);

/// [`super::Mod::set_setting`] for No Scope's `hidden_combo_count`.
pub(super) fn set_hidden_combo_count(slot: &mut i32, value: &SettingValue) -> bool {
    store(
        slot,
        to_i32(value).map(|v| set_bindable_int(v, HIDDEN_COMBO_COUNT.1, HIDDEN_COMBO_COUNT.2)),
    )
}

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModGrow.cs, OsuModDeflate.cs (StartScale)
/// `StartScale` of Grow: default, minimum, maximum.
pub(super) const GROW_SCALE: (f32, f32, f32) = (0.5, 0.0, 0.99);
/// `Precision = 0.01` of Grow's `StartScale`, as decimal places.
pub(super) const GROW_SCALE_DECIMALS: u32 = 2;
/// `StartScale` of Deflate: default, minimum, maximum.
pub(super) const DEFLATE_SCALE: (f32, f32, f32) = (2.0, 1.0, 25.0);
/// `Precision = 0.1` of Deflate's `StartScale`, as decimal places.
pub(super) const DEFLATE_SCALE_DECIMALS: u32 = 1;

/// [`super::Mod::set_setting`] for a `start_scale` bounded by `range` with `decimals` places.
pub(super) fn set_start_scale(
    slot: &mut f32,
    value: &SettingValue,
    range: (f32, f32, f32),
    decimals: u32,
) -> bool {
    // `Convert.ChangeType` to `float` narrows the double.
    store(
        slot,
        to_f64(value).and_then(|v| set_bindable_float(v as f32, range.1, range.2, decimals)),
    )
}

/// Whether `start_scale` is off its default `range.0`, at `decimals` places of precision.
pub(super) fn start_scale_changed(start_scale: f32, range: (f32, f32, f32), decimals: u32) -> bool {
    let precision = [1.0f32, 0.1, 0.01][decimals as usize];
    !is_default(
        f64::from(start_scale),
        f64::from(range.0),
        f64::from(precision),
    )
}

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Scoring/OsuScoreMultiplierCalculatorV2.cs (deflateMultiplier)
/// Deflate's V2 multiplier: 0.02 less for each step of the start scale above its default.
pub(super) fn deflate_multiplier(start_scale: f32) -> f64 {
    1.0 - crate::dotnet::max(0.0, 0.02 * f64::from(start_scale - DEFLATE_SCALE.0))
}

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModWiggle.cs (Strength)
/// `Strength` of Wiggle: default, minimum (`0.1f` widened), maximum.
pub(super) const WIGGLE_STRENGTH: (f64, f64, f64) = (1.0, 0.1f32 as f64, 2.0);
/// `Precision = 0.1f` of `Strength`: a `float` widened to `double`.
pub(super) const WIGGLE_STRENGTH_PRECISION: f64 = 0.1f32 as f64;
/// The value of a fresh Wiggle's `Strength`: setting the precision re-applies the default 1
/// through the precision's `decimal`, 0.100000001490116, so it becomes ten of those.
pub(super) const WIGGLE_STRENGTH_INITIAL: f64 = 1.000_000_014_901_16;
/// `Precision = 0.1` of `Strength`, as the decimal places the panel shows.
pub(super) const WIGGLE_STRENGTH_DECIMALS: u32 = 1;

/// [`super::Mod::set_setting`] for Wiggle's `strength`.
pub(super) fn set_wiggle_strength(slot: &mut f64, value: &SettingValue) -> bool {
    store(
        slot,
        to_f64(value).and_then(|v| {
            set_bindable_double_by(
                v,
                WIGGLE_STRENGTH.1,
                WIGGLE_STRENGTH.2,
                WIGGLE_STRENGTH_PRECISION,
            )
        }),
    )
}

/// Whether Wiggle's `strength` is off its default.
pub(super) fn wiggle_strength_changed(strength: f64) -> bool {
    !is_default(strength, WIGGLE_STRENGTH.0, WIGGLE_STRENGTH_PRECISION)
}

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModMagnetised.cs (AttractionStrength), OsuModRepel.cs (RepulsionStrength)
/// `AttractionStrength` of Magnetised and `RepulsionStrength` of Repel: default, minimum,
/// maximum.
pub(super) const PULL_STRENGTH: (f32, f32, f32) = (0.5, 0.05, 1.0);
/// Their `Precision = 0.05f`, whose 7-digit `decimal` is 5 × 10⁻².
const PULL_STEP: (u64, u32) = (5, 2);

/// [`super::Mod::set_setting`] for Magnetised's or Repel's strength.
pub(super) fn set_pull_strength(slot: &mut f32, value: &SettingValue) -> bool {
    // `Convert.ChangeType` to `float` narrows the double.
    store(
        slot,
        to_f64(value).and_then(|v| {
            set_bindable_float_step(
                v as f32,
                PULL_STRENGTH.1,
                PULL_STRENGTH.2,
                PULL_STEP.0,
                PULL_STEP.1,
            )
        }),
    )
}

/// Whether Magnetised's or Repel's strength is off its default.
pub(super) fn pull_strength_changed(strength: f32) -> bool {
    !is_default(
        f64::from(strength),
        f64::from(PULL_STRENGTH.0),
        f64::from(0.05f32),
    )
}

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModFreezeFrame.cs (ApplyToBeatmap, applyFadeInAdjustment)
/// Freeze Frame: every object but a spinner appears when the last new combo before it did,
/// its preempt longer by the time since that combo's start (0 before the first new combo).
/// So do a slider's head, tail and first three repeats, by their own start times; ticks are
/// left, as lazer leaves them for the snaking.
pub(super) fn freeze_frame(beatmap: &mut Beatmap) {
    let mut last_new_combo_time = 0.0;
    for object in &mut beatmap.hit_objects {
        if object.new_combo {
            last_new_combo_time = object.start_time;
        }
        let start_time = object.start_time;
        match &mut object.kind {
            OsuHitObjectKind::Spinner(_) => {}
            OsuHitObjectKind::Circle => {
                object.defaults.time_preempt += start_time - last_new_combo_time;
            }
            OsuHitObjectKind::Slider(slider) => {
                object.defaults.time_preempt += start_time - last_new_combo_time;
                let mut repeats = 0;
                for nested in &mut slider.nested {
                    match nested.kind {
                        NestedKind::Tick { .. } => continue,
                        NestedKind::Repeat { .. } => {
                            if repeats > 2 {
                                continue;
                            }
                            repeats += 1;
                        }
                        NestedKind::Head | NestedKind::Tail { .. } => {}
                    }
                    nested.defaults.time_preempt += nested.start_time - last_new_combo_time;
                }
            }
        }
    }
}

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Rulesets/Mods/ModBarrelRoll.cs (SpinSpeed)
/// `SpinSpeed` of Barrel Roll, in turns a minute: default, minimum, maximum.
pub(super) const ROLL_SPEED: (f64, f64, f64) = (0.5, 0.02, 12.0);
/// `Precision = 0.01` of `SpinSpeed`, as decimal places.
pub(super) const ROLL_SPEED_DECIMALS: u32 = 2;
// Ported from osu-framework 2026.921.1: osu.Framework/Graphics/Drawable.cs (RotationDirection)
/// The members of `RotationDirection` as `Enum.Parse` sees them.
pub(super) const ROTATION_DIRECTION_NAMES: [(&str, i32); 2] =
    [("Clockwise", 0), ("Counterclockwise", 1)];

/// [`super::Mod::set_setting`] for Barrel Roll's `spin_speed`.
pub(super) fn set_roll_speed(slot: &mut f64, value: &SettingValue) -> bool {
    store(
        slot,
        to_f64(value)
            .and_then(|v| set_bindable_double(v, ROLL_SPEED.1, ROLL_SPEED.2, ROLL_SPEED_DECIMALS)),
    )
}

/// [`super::Mod::set_setting`] for Barrel Roll's `direction`.
pub(super) fn set_roll_direction(slot: &mut i32, value: &SettingValue) -> bool {
    store(slot, to_enum(value, &ROTATION_DIRECTION_NAMES))
}

/// Whether Barrel Roll's `spin_speed` is off its default.
pub(super) fn roll_speed_changed(spin_speed: f64) -> bool {
    !is_default(spin_speed, ROLL_SPEED.0, 0.01)
}

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Rulesets/Mods/ModBarrelRoll.cs (Update)
/// Barrel Roll's rotation of the playfield at gameplay `time`, in degrees clockwise.
pub fn barrel_roll_rotation(spin_speed: f64, direction: i32, time: f64) -> f32 {
    let sign = if direction == 1 { -1.0 } else { 1.0 };
    sign * 360.0 * (time / 60000.0 * spin_speed) as f32
}

/// The sine and cosine of Barrel Roll's turn of `degrees`, correctly rounded
/// (ADR-0031): input reaches the turned
/// playfield through them, so they are the same on every platform.
pub fn barrel_roll_sin_cos(degrees: f32) -> (f32, f32) {
    let radians = degrees.to_radians();
    (crate::math::sinf(radians), crate::math::cosf(radians))
}

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModDepth.cs (MaxDepth)
/// `MaxDepth` of Depth: default, minimum, maximum.
pub(super) const MAX_DEPTH: (f32, f32, f32) = (100.0, 50.0, 200.0);
/// Its `Precision = 10`.
const MAX_DEPTH_STEP: (u64, u32) = (10, 0);

/// [`super::Mod::set_setting`] for Depth's `max_depth`.
pub(super) fn set_max_depth(slot: &mut f32, value: &SettingValue) -> bool {
    store(
        slot,
        to_f64(value).and_then(|v| {
            set_bindable_float_step(
                v as f32,
                MAX_DEPTH.1,
                MAX_DEPTH.2,
                MAX_DEPTH_STEP.0,
                MAX_DEPTH_STEP.1,
            )
        }),
    )
}

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModBloom.cs (MaxSizeComboCount, MaxCursorSize)
/// `MaxSizeComboCount` of Bloom: default, minimum, maximum.
pub(super) const BLOOM_COMBO: (i32, i32, i32) = (50, 5, 100);
/// `MaxCursorSize` of Bloom: default, minimum, maximum.
pub(super) const BLOOM_SIZE: (f32, f32, f32) = (10.0, 5.0, 15.0);
/// Its `Precision = 0.5f`, whose 7-digit `decimal` is 5 × 10⁻¹.
const BLOOM_SIZE_STEP: (u64, u32) = (5, 1);

/// [`super::Mod::set_setting`] for Bloom's `max_cursor_size`.
pub(super) fn set_bloom_size(slot: &mut f32, value: &SettingValue) -> bool {
    store(
        slot,
        to_f64(value).and_then(|v| {
            set_bindable_float_step(
                v as f32,
                BLOOM_SIZE.1,
                BLOOM_SIZE.2,
                BLOOM_SIZE_STEP.0,
                BLOOM_SIZE_STEP.1,
            )
        }),
    )
}

/// [`super::Mod::set_setting`] for Bloom's `max_size_combo_count`.
pub(super) fn set_bloom_combo(slot: &mut i32, value: &SettingValue) -> bool {
    store(
        slot,
        super::setting::to_i32(value)
            .map(|v| super::setting::set_bindable_int(v, BLOOM_COMBO.1, BLOOM_COMBO.2)),
    )
}
