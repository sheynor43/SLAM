//! Watches the output sinks and the default one (ADR-0319), on a connection and a thread of
//! its own (`slam-audio-watch`) that lives as long as the host keeps the watch.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

use pipewire as pw;
use pw::types::ObjectType;

use slam_audio_abi::HostWatch;

use crate::AudioError;
use crate::backend::{CONNECT_TIMEOUT, DEFAULT_SINK_KEY, unavailable};

/// A running watch. Dropping it ends the thread and joins it.
pub(crate) struct PwWatch {
    quit: pw::channel::Sender<()>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for PwWatch {
    fn drop(&mut self) {
        // The thread may have ended with the server.
        let _ = self.quit.send(());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Starts watching; returns once connected to the server.
pub(crate) fn start(host: HostWatch) -> Result<PwWatch, AudioError> {
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let (quit_tx, quit_rx) = pw::channel::channel();
    let thread = thread::Builder::new()
        .name("slam-audio-watch".to_owned())
        .spawn(move || {
            if let Err(err) = run(host, quit_rx, &ready_tx) {
                // Nobody listens once the watch started.
                let _ = ready_tx.try_send(Err(err));
            }
        })
        .map_err(|err| AudioError::Stream(format!("spawning PipeWire watch: {err}")))?;
    let watch = PwWatch {
        quit: quit_tx,
        thread: Some(thread),
    };
    match ready_rx.recv_timeout(CONNECT_TIMEOUT) {
        Ok(Ok(())) => Ok(watch),
        Ok(Err(err)) => Err(err),
        Err(_) => Err(AudioError::Unavailable(
            "PipeWire: the device watch did not start".to_owned(),
        )),
    }
}

fn run(
    host: HostWatch,
    quit: pw::channel::Receiver<()>,
    ready: &mpsc::SyncSender<Result<(), AudioError>>,
) -> Result<(), AudioError> {
    // SAFETY: the host keeps `user` valid until the watch ends, which joins this thread.
    let changed = move || unsafe { (host.changed)(host.user) };
    // SAFETY: as above.
    let ended = move || unsafe { (host.ended)(host.user) };

    pw::init();
    let mainloop = pw::main_loop::MainLoopRc::new(None).map_err(unavailable)?;
    let context = pw::context::ContextRc::new(&mainloop, None).map_err(unavailable)?;
    let core = context.connect_rc(None).map_err(unavailable)?;
    let registry = core.get_registry_rc().map_err(unavailable)?;

    let _core_listener = core
        .add_listener_local()
        .error({
            let mainloop = mainloop.clone();
            move |id, _seq, _res, _message| {
                // An error of another object (one that went while it was bound) is its own.
                if id == pw::core::PW_ID_CORE {
                    ended();
                    mainloop.quit();
                }
            }
        })
        .register();

    let sinks = Rc::new(RefCell::new(HashSet::new()));
    let defaults = Rc::new(RefCell::new(Vec::new()));
    let _registry_listener = registry
        .add_listener_local()
        .global({
            let registry = registry.downgrade();
            let sinks = Rc::clone(&sinks);
            let defaults = Rc::clone(&defaults);
            move |global| {
                let Some(props) = global.props else { return };
                match global.type_ {
                    ObjectType::Node if props.get(*pw::keys::MEDIA_CLASS) == Some("Audio/Sink") => {
                        sinks.borrow_mut().insert(global.id);
                        changed();
                    }
                    ObjectType::Metadata if props.get("metadata.name") == Some("default") => {
                        let Some(registry) = registry.upgrade() else {
                            return;
                        };
                        let Ok(metadata) = registry.bind::<pw::metadata::Metadata, _>(global)
                        else {
                            return;
                        };
                        let listener = metadata
                            .add_listener_local()
                            .property(move |_subject, key, _type, _value| {
                                // No key: everything was cleared.
                                if key.is_none_or(|key| key == DEFAULT_SINK_KEY) {
                                    changed();
                                }
                                0
                            })
                            .register();
                        // The listener goes first: its hook is in the proxy.
                        defaults.borrow_mut().push((global.id, listener, metadata));
                    }
                    _ => {}
                }
            }
        })
        .global_remove({
            let sinks = Rc::clone(&sinks);
            let defaults = Rc::clone(&defaults);
            move |id| {
                defaults.borrow_mut().retain(|(of, ..)| *of != id);
                if sinks.borrow_mut().remove(&id) {
                    changed();
                }
            }
        })
        .register();

    let _quit = quit.attach(mainloop.loop_(), {
        let mainloop = mainloop.clone();
        move |()| mainloop.quit()
    });
    let _ = ready.send(Ok(()));
    mainloop.run();
    // Before the registry and the core they came from.
    defaults.borrow_mut().clear();
    Ok(())
}
