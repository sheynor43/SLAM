//! Headless replay playback: replay frames as input and the simulator that steps the rules
//! through them (ADR-0028, ADR-0029).

pub mod export;
pub mod input;
pub mod life_bar;
pub mod record;
mod recorded_play;
pub mod sim;

pub use export::{LAZER_REPLAY_VERSION, PlayScore, ReplayInfo, legacy_buttons, replay_of_play};
pub use input::{
    ActionEvent, Actions, InputFrame, InputState, MAX_STEP_EVENTS, ReplayCursor, ReplayInput,
};
pub use life_bar::LifeBar;
pub use record::{RECORD_FRAME_RATE, ReplayRecorder};
pub use sim::{LIVE_FRAME_INTERVAL_NS, NoRules, Rules, Simulator, StepInput, UPDATE_INTERVAL};
