//! What the output thread opens and watches outputs with (ADR-0089, ADR-0319).

use super::host::{Audio, pick_backend, pick_device};
use super::*;

/// Opens outputs and lists devices on the output thread (ADR-0089).
pub(super) struct AppOpener {
    pub(super) registry: Arc<FontRegistry>,
    pub(super) theme: Theme,
    pub(super) localizer: Arc<Localizer>,
    pub(super) watch: Watch,
    /// Opens that may still fail for a system that is not ready.
    pub(super) patience: u8,
}

/// How many opens in a row wait for the chosen device while the system names no default.
/// Some systems never name one.
pub(super) const PATIENCE: u8 = 3;

/// How long a device watch that did not start is left alone.
const WATCH_RETRY: Duration = Duration::from_secs(5);

/// The watch over the output devices (ADR-0319), started anew when its server goes or the
/// backend changes.
#[derive(Default)]
pub(super) struct Watch {
    running: Option<(Backend, slam_audio::DeviceWatch)>,
    /// What the watches before this one counted.
    before: u64,
    next_try: Option<Instant>,
}

impl Watch {
    fn changes(&mut self, backend: Backend) -> u64 {
        if let Some((of, watch)) = &self.running {
            if *of == backend && !watch.has_ended() {
                return self.before + watch.changes();
            }
            // The server's return is a change too.
            self.before += watch.changes() + 1;
            self.running = None;
        }
        let now = Instant::now();
        if self.next_try.is_none_or(|at| now >= at) {
            match slam_audio::watch_devices(backend) {
                Ok(watch) => {
                    self.next_try = None;
                    self.running = Some((backend, watch));
                }
                Err(e) => {
                    tracing::debug!("audio: cannot watch the devices: {e}");
                    self.next_try = Some(now + WATCH_RETRY);
                }
            }
        }
        self.before
    }
}

/// An open output as the output thread keeps it.
pub(super) struct OpenOutput {
    pub(super) stream: slam_audio::OutputStream,
    /// The backend asked for, before any fallback.
    pub(super) backend: Backend,
    /// The device it was opened on, if known.
    pub(super) device: Option<String>,
    /// Opened at a play's rate rather than its device's.
    pub(super) kept_rate: bool,
}

impl output::Opener for AppOpener {
    type Audio = Audio;
    type Stream = OpenOutput;

    fn open(
        &mut self,
        settings: &crate::settings::Audio,
        rate: Option<u32>,
    ) -> Result<(Audio, OpenOutput), output::OpenError> {
        let opened = open_audio(settings, rate, self.patience > 0);
        self.patience = match &opened {
            Ok(_) => PATIENCE,
            Err(_) => self.patience.saturating_sub(1),
        };
        opened
    }

    fn failed(&self, output: &OpenOutput) -> bool {
        output.stream.counters().failed.load(Ordering::Relaxed)
    }

    fn changes(&mut self, settings: &crate::settings::Audio) -> u64 {
        // Every few milliseconds: no warning about a backend this build lacks.
        let backend = settings
            .backend
            .as_deref()
            .and_then(Backend::from_name)
            .or_else(|| Backend::available().first().copied());
        backend.map_or(0, |backend| self.watch.changes(backend))
    }

    fn fit(&mut self, settings: &crate::settings::Audio, output: &OpenOutput) -> output::Fit {
        let Some(backend) = pick_backend(settings.backend.as_deref(), Backend::available()) else {
            return output::Fit::Fits;
        };
        // A server that does not answer moves nothing.
        let Ok(listed) = slam_audio::devices(backend) else {
            return output::Fit::Fits;
        };
        let device = pick_device(settings.device.as_deref(), Some(&listed));
        let id = device
            .clone()
            .or_else(|| slam_audio::default_device(backend).ok().flatten());
        if backend != output.backend || id.is_some() && id != output.device {
            return output::Fit::OtherDevice;
        }
        let rate = || slam_audio::stream_rate(slam_audio::device_rate(backend, device.as_deref()));
        if output.kept_rate && rate() != output.stream.config().sample_rate {
            return output::Fit::OtherRate;
        }
        output::Fit::Fits
    }

    fn devices(&mut self, settings: &crate::settings::Audio) -> Vec<slam_audio::DeviceInfo> {
        output_devices(settings)
    }

    fn view(
        &mut self,
        devices: &[slam_audio::DeviceInfo],
        saved: Option<&str>,
    ) -> Option<DropdownView> {
        Some(rows::device_view(
            &self.registry,
            self.theme,
            &self.localizer,
            devices.to_vec(),
            saved,
        ))
    }
}
