//! Gameplay presentation: playfield layout, hit object and cursor drawables, live input, hitsounds, gameplay screen.

pub mod aim_error;
mod attempt_trace;
pub use attempt_trace::{MAX_MISSES, TimedHit};
pub mod auto;
pub mod background;
pub mod bloom;
pub mod break_countdown;
pub mod bubbles;
pub mod circles;
pub mod colour_hit_error;
pub mod combo_burst;
pub mod combo_counter;
pub mod cursor;
pub mod fail;
pub mod follow_points;
pub mod fps_counter;
pub mod fps_graph;
pub mod fps_view;
pub mod fun_looks;
pub mod gameplay_sounds;
pub mod health_bar;
pub mod health_graph;
pub mod hit_error;
pub mod hitsounds;
pub mod hotkeys;
pub mod hud;
pub mod hud_info;
pub mod input;
pub mod judgements;
pub mod key_overlay;
pub mod kiai;
pub mod legacy_hit_error;
pub mod legacy_text;
pub mod menu_overlay;
pub mod metronome;
pub mod metronome_view;
pub mod mod_cover;
mod muted;
pub mod no_scope;
pub mod offset;
pub mod particles;
pub mod pause_loop;
pub mod playfield;
pub mod practice;
pub mod practice_view;
pub mod restart;
pub mod resume;
pub mod ring;
pub mod ripple;
pub mod service;
pub mod session;
pub mod shake;
pub mod skip;
pub mod slider_body;
pub mod sliders;
pub mod smoke;
pub mod song_progress;
pub mod spinners;
pub mod time;

pub use background::{BackgroundSettings, BackgroundView};
pub use fps_counter::{
    AudioFigures, FpsCell, FpsCorner, FpsCounter, FpsLabels, FpsMode, FpsRow, FpsTexts, FpsView,
    InputFigures, ThreadFigures,
};
pub use fps_graph::FrameGraph;
pub use gameplay_sounds::{GameplaySounds, SoundSettings, VoiceSink};
pub use hitsounds::{Hitsound, Hitsounds, SampleCache, SampleSkins, Sound};
pub use hotkeys::{GlobalAction, Hotkeys};
pub use hud::{HudLabels, HudSetup, HudView};
pub use input::{Binding, Bindings, ClockTime, GameTime, Input, LiveInput};
pub use menu_overlay::{MenuLabels, MenuView};
pub use playfield::PlayfieldLayout;
pub use session::{
    FinishedAttempt, FrameTextures, HudValues, LivePp, PlayResults, PlaySession, PlaySnapshot,
    PlayState, PlayTextures, PlayView,
};
pub use time::{Offsets, game_time, track_time_for};
