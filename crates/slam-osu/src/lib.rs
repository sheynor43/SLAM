//! osu!standard gameplay rules: beatmap processing, sliders, hit windows, judgement, health, scoring, mods.

#![warn(missing_docs)]

pub mod adaptive_speed;
pub mod auto;
mod autoplay;
pub mod beatmap;
pub mod breaks;
pub mod control_points;
pub mod difficulty;
mod dotnet;
pub mod events;
pub(crate) mod generation;
pub mod health;
pub mod hit_events;
pub mod hit_windows;
pub mod judgement;
pub mod lead_in;
mod math;
pub mod mods;
pub mod net_random;
pub mod object_depth;
pub mod object_motion;
pub mod object_pull;
pub mod object_tween;
pub mod objects;
pub mod path;
pub mod play_speed;
mod precision;
pub mod profile;
pub mod replay;
pub mod rules;
pub mod samples;
pub mod score_v1;
pub mod scoring;
pub mod stacking;
pub mod stars;
pub mod statistics;

pub use beatmap::{Beatmap, BeatmapError, Difficulty};
pub use health::HealthProcessor;
pub use mods::{GameplayMod, Mod, ModSet};
pub use path::SliderPath;
pub use profile::RulesProfile;
pub use scoring::ScoreProcessor;
/// Positions in osu!pixels, as gameplay uses them.
pub use slam_formats::osu::Vec2;
