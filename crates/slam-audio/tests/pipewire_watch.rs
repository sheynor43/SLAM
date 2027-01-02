//! The device watch (ADR-0319) against a PipeWire server of its own, without the session's
//! sound or its hardware. Ignored by default: it needs the `pipewire` and `pw-cli` programs
//! and the plugin built first (ADR-0205):
//! `cargo build -p slam-audio-pw && cargo test -p slam-audio --test pipewire_watch -- --ignored`.
//! Alone in its file: it points this process at its server.
#![cfg(target_os = "linux")]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use slam_audio::{Backend, DeviceWatch};

struct Server {
    process: Child,
    dir: PathBuf,
}

impl Server {
    fn start(dir: &Path) -> Server {
        std::fs::create_dir_all(dir).unwrap();
        let process = Command::new("pipewire")
            .env("PIPEWIRE_RUNTIME_DIR", dir)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("starting pipewire");
        let server = Server {
            process,
            dir: dir.to_owned(),
        };
        wait("the server's socket", || dir.join("pipewire-0").exists());
        server
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn wait(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < deadline, "waited for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn sinks() -> Vec<String> {
    let devices = slam_audio::devices(Backend::PipeWire).expect("listing devices");
    devices.into_iter().map(|d| d.id).collect()
}

/// A sink that lives as long as its `pw-cli`.
fn add_sink(dir: &Path) -> Child {
    let mut cli = Command::new("pw-cli")
        .env("PIPEWIRE_RUNTIME_DIR", dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("starting pw-cli");
    let node = "create-node adapter { factory.name=support.null-audio-sink \
                node.name=slam-test media.class=Audio/Sink }\n";
    let stdin = cli.stdin.as_mut().unwrap();
    stdin.write_all(node.as_bytes()).unwrap();
    stdin.flush().unwrap();
    cli
}

#[test]
#[ignore = "needs the pipewire and pw-cli programs"]
fn the_watch_counts_sinks_that_come_and_go_and_ends_with_the_server() {
    let dir = std::env::temp_dir().join(format!("slam-pw-watch-{}", std::process::id()));
    // SAFETY: the only test of this process; nothing else reads the environment yet.
    unsafe { std::env::set_var("PIPEWIRE_RUNTIME_DIR", &dir) };
    let server = Server::start(&dir);
    assert!(sinks().is_empty(), "not the test's own server");

    let watch: DeviceWatch = slam_audio::watch_devices(Backend::PipeWire).expect("watching");
    std::thread::sleep(Duration::from_millis(200));
    let quiet = watch.changes();
    let mut sink = add_sink(&dir);
    wait("the sink to come", || watch.changes() > quiet);
    assert_eq!(sinks(), ["slam-test"]);

    let before = watch.changes();
    sink.kill().unwrap();
    sink.wait().unwrap();
    wait("the sink to go", || watch.changes() > before);
    assert!(!watch.has_ended());

    drop(server);
    wait("the watch to end", || watch.has_ended());
    // Joins a thread that has already ended.
    drop(watch);
    assert!(slam_audio::watch_devices(Backend::PipeWire).is_err());

    let server = Server::start(&dir);
    let watch = slam_audio::watch_devices(Backend::PipeWire).expect("watching the next server");
    let closing = Instant::now();
    drop(watch);
    assert!(closing.elapsed() < Duration::from_secs(1));
    drop(server);
}
