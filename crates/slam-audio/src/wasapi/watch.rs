//! Output device changes through `IMMNotificationClient` (ADR-0319).

use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{
    DEVICE_STATE, EDataFlow, ERole, IMMNotificationClient, IMMNotificationClient_Impl, eConsole,
    eRender,
};
use windows::core::{PCWSTR, implement};

use super::com::{Com, enumerator, unavailable};
use crate::hal::{AudioError, WatchHandle, WatchState};

/// How long [`watch_devices`] waits for the thread to subscribe.
const START_TIMEOUT: Duration = Duration::from_secs(5);

/// Counts the notifications. They come on a thread of the system, which must not wait:
/// one atomic each.
#[implement(IMMNotificationClient)]
struct Listener {
    state: Arc<WatchState>,
}

impl IMMNotificationClient_Impl for Listener_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> windows::core::Result<()> {
        self.state.change();
        Ok(())
    }

    fn OnDeviceAdded(&self, _: &PCWSTR) -> windows::core::Result<()> {
        self.state.change();
        Ok(())
    }

    fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows::core::Result<()> {
        self.state.change();
        Ok(())
    }

    fn OnDefaultDeviceChanged(
        &self,
        flow: EDataFlow,
        role: ERole,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        // The role an output without a device opens with.
        if flow == eRender && role == eConsole {
            self.state.change();
        }
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> windows::core::Result<()> {
        // Volumes and names: the devices are the same.
        Ok(())
    }
}

/// A subscription and the thread that keeps COM up for it. Dropping it unsubscribes and
/// joins the thread.
pub(crate) struct WasapiWatch {
    /// Closed to end the thread.
    quit: Option<mpsc::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl WatchHandle for WasapiWatch {}

impl Drop for WasapiWatch {
    fn drop(&mut self) {
        drop(self.quit.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub(crate) fn watch_devices(state: Arc<WatchState>) -> Result<WasapiWatch, AudioError> {
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let (quit_tx, quit_rx) = mpsc::channel();
    let thread = thread::Builder::new()
        .name("slam-audio-watch".to_owned())
        .spawn(move || {
            if let Err(err) = run(state, &quit_rx, &ready_tx) {
                let _ = ready_tx.try_send(Err(unavailable(err)));
            }
        })
        .map_err(|err| AudioError::Stream(format!("spawning WASAPI watch: {err}")))?;
    let mut watch = WasapiWatch {
        quit: Some(quit_tx),
        thread: Some(thread),
    };
    match ready_rx.recv_timeout(START_TIMEOUT) {
        Ok(Ok(())) => Ok(watch),
        Ok(Err(err)) => Err(err),
        Err(_) => {
            // Stuck in a driver: a join would wait with it. It ends by itself.
            drop(watch.thread.take());
            Err(AudioError::Unavailable(
                "WASAPI: the device watch did not start".to_owned(),
            ))
        }
    }
}

fn run(
    state: Arc<WatchState>,
    quit: &mpsc::Receiver<()>,
    ready: &mpsc::SyncSender<Result<(), AudioError>>,
) -> windows::core::Result<()> {
    let _com = Com::init()?;
    let enumerator = enumerator()?;
    let listener: IMMNotificationClient = Listener { state }.into();
    // SAFETY: valid interfaces; the listener is unregistered below, before it is released.
    unsafe { enumerator.RegisterEndpointNotificationCallback(&listener) }?;
    let _ = ready.try_send(Ok(()));
    // Returns once the watch drops its end.
    let _ = quit.recv();
    // SAFETY: the listener registered above; no call to it runs after this returns.
    unsafe { enumerator.UnregisterEndpointNotificationCallback(&listener) }
}
