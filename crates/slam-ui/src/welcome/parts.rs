//! What a page of the installer's frame is made of, besides the welcome window's own parts
//! (ADR-0284).

use super::{Badge, Id};

/// The shape of the window a page is laid out in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Frame {
    /// The welcome window: a plate over the screens, which it dims.
    #[default]
    Welcome,
    /// The installer's: all of the program's own window, 920×580 of the mockup.
    Installer,
}

/// What the main button is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Action {
    #[default]
    Primary,
    /// Dimmed, takes no pointer.
    Disabled,
    /// A dangerous one: [`super::WelcomeEvent::Next`] comes once it has been held to the
    /// end.
    Hold,
}

/// How a path's field stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PathState {
    #[default]
    Usual,
    Error,
    /// Only shown: dimmed.
    Shown,
}

/// A folder's path, with a button beside it that chooses another.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PathField {
    pub text: String,
    pub state: PathState,
    pub button: Option<(Id, String)>,
}

/// What a message is about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tone {
    #[default]
    Warning,
    Error,
}

/// Where a stage of the work stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    Done,
    Running,
    #[default]
    Waiting,
}

/// How far the work is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress {
    pub title: String,
    /// 0 to 1.
    pub done: f32,
    pub percent: String,
    pub stages: Vec<(Stage, String)>,
}

/// A line of a badge and a text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub badge: Badge,
    pub text: String,
}
