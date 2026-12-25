//! The shortcuts to an installed game (ADR-0284).

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(windows)]
pub mod windows;
