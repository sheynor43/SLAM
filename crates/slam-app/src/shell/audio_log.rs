//! The one log line that says what the audio output was granted when it opened.

/// What the output stream was asked for and what the backend gave.
pub(super) struct Granted<'a> {
    pub requested_backend: &'a str,
    pub backend: &'a str,
    /// The device's name, else its id, else `default`.
    pub device: &'a str,
    pub sample_rate: u32,
    pub requested_frames: u32,
    pub frames: u32,
}

impl Granted<'_> {
    /// The line for the log: backend (with the one asked for after a fallback), device,
    /// buffer frames with their length in milliseconds, rate.
    pub fn line(&self) -> String {
        let fallback = if self.requested_backend == self.backend {
            String::new()
        } else {
            format!(" (asked {})", self.requested_backend)
        };
        let ms = if self.sample_rate == 0 {
            0.0
        } else {
            f64::from(self.frames) * 1000.0 / f64::from(self.sample_rate)
        };
        format!(
            "audio: output open backend={}{fallback} device={:?} buffer_frames={} (asked {}, {ms:.2} ms) sample_rate={}",
            self.backend, self.device, self.frames, self.requested_frames, self.sample_rate
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_names_what_was_granted() {
        let granted = Granted {
            requested_backend: "wasapi-exclusive",
            backend: "wasapi-low-latency",
            device: "Speakers",
            sample_rate: 48_000,
            requested_frames: 128,
            frames: 96,
        };
        assert_eq!(
            granted.line(),
            "audio: output open backend=wasapi-low-latency (asked wasapi-exclusive) \
             device=\"Speakers\" buffer_frames=96 (asked 128, 2.00 ms) sample_rate=48000"
        );
    }

    #[test]
    fn no_fallback_note_when_the_backend_is_as_asked() {
        let granted = Granted {
            requested_backend: "pipewire",
            backend: "pipewire",
            device: "default",
            sample_rate: 0,
            requested_frames: 128,
            frames: 128,
        };
        assert!(!granted.line().contains("(asked pipewire)"));
        assert!(granted.line().contains("0.00 ms"));
    }
}
