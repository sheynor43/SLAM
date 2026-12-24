#[cfg(unix)]
use std::sync::mpsc::Receiver;
use std::sync::mpsc::channel;
#[cfg(unix)]
use std::time::Duration;

use super::*;

fn paths(list: &[&str]) -> Vec<PathBuf> {
    list.iter().map(PathBuf::from).collect()
}

#[test]
fn encode_decode_round_trip() {
    let list = paths(&["/songs/a.osz", "/skins/b.OSK", "/replays/c d.osr"]);
    assert_eq!(decode_paths(&encode_paths(&list)), list);
}

#[test]
fn decode_stops_at_64_paths() {
    let list: Vec<PathBuf> = (0..65)
        .map(|i| PathBuf::from(format!("/m/{i}.osz")))
        .collect();
    let decoded = decode_paths(&encode_paths(&list));
    assert_eq!(decoded.len(), MAX_PATHS);
    assert_eq!(decoded[..], list[..MAX_PATHS]);
}

#[test]
fn decode_cuts_at_the_byte_limit_on_a_whole_line() {
    let line = format!("/m/{}.osz\n", "x".repeat(4000));
    let message = line.repeat(20);
    assert!(message.len() > MAX_BYTES);
    let decoded = decode_paths(message.as_bytes());
    assert_eq!(decoded.len(), MAX_BYTES / line.len());
    // A single line over the limit leaves nothing.
    assert!(decode_paths("a".repeat(MAX_BYTES + 10).as_bytes()).is_empty());
}

#[test]
fn decode_skips_what_is_not_an_import_path() {
    let mut message = b"/a/ok.osz\n\n/a/notes.txt\n/a/noext\n".to_vec();
    message.extend_from_slice(b"/a/\xff\xfe.osz\n");
    message.extend_from_slice(b"/a/two.osr\r\n/a/last.slamhud");
    assert_eq!(
        decode_paths(&message),
        paths(&["/a/ok.osz", "/a/two.osr", "/a/last.slamhud"])
    );
}

#[test]
fn encode_leaves_out_paths_with_line_breaks() {
    assert_eq!(
        encode_paths(&paths(&["/a/b\nc.osz", "/a/d.osz"])),
        b"/a/d.osz\n"
    );
}

#[test]
fn channel_name_is_stable_and_per_folder() {
    let a = channel_name(Path::new("/nonexistent/slam-a"));
    assert_eq!(a, channel_name(Path::new("/nonexistent/slam-a")));
    assert_ne!(a, channel_name(Path::new("/nonexistent/slam-b")));
    assert_eq!(a.len(), "slam-".len() + 16);
    assert!(a.starts_with("slam-"));
    // FNV-1a test vector: the hash of the empty input is the offset basis.
    assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
    assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
}

// The socket tests below are Unix-only: the named pipe is checked on Windows by hand.
// The last test runs on both.
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Temp {
        let dir = std::env::temp_dir().join(format!("slam-inst-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Temp(dir)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(unix)]
fn receive(rx: &Receiver<PathBuf>, count: usize) -> Vec<PathBuf> {
    (0..count)
        .map(|_| rx.recv_timeout(Duration::from_secs(5)).unwrap())
        .collect()
}

#[cfg(unix)]
#[test]
fn forwarded_paths_arrive_and_wake() {
    let dir = Temp::new("fwd");
    let data = dir.0.join("data");
    let (tx, rx) = channel();
    let (wake_tx, wake_rx) = channel();
    let listener = Listener::start_in(&dir.0, &data, tx, move || {
        let _ = wake_tx.send(());
    })
    .expect("listener starts");
    let list = paths(&["/songs/one.osz", "/skins/two.osk"]);
    assert!(try_forward_in(&dir.0, &data, &list));
    assert_eq!(receive(&rx, 2), list);
    wake_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    // Another folder has no listener.
    assert!(!try_forward_in(&dir.0, &dir.0.join("other"), &list));
    let socket = dir.0.join(format!("{}.sock", channel_name(&data)));
    assert!(socket.exists());
    drop(listener);
    assert!(!socket.exists());
    assert!(!try_forward_in(&dir.0, &data, &list));
}

#[cfg(unix)]
#[test]
fn a_stale_socket_is_replaced() {
    let dir = Temp::new("stale");
    let data = dir.0.join("data");
    let socket = dir.0.join(format!("{}.sock", channel_name(&data)));
    // A socket file whose owner is gone: bound, then closed without removing the file.
    drop(std::os::unix::net::UnixListener::bind(&socket).unwrap());
    assert!(socket.exists());
    let (tx, rx) = channel();
    let _listener = Listener::start_in(&dir.0, &data, tx, || {}).expect("stale file replaced");
    assert!(try_forward_in(&dir.0, &data, &paths(&["/a/x.osz"])));
    assert_eq!(receive(&rx, 1), paths(&["/a/x.osz"]));
}

#[cfg(unix)]
#[test]
fn a_live_listener_is_not_taken_over() {
    let dir = Temp::new("live");
    let data = dir.0.join("data");
    let (tx, _rx) = channel();
    let _first = Listener::start_in(&dir.0, &data, tx.clone(), || {}).unwrap();
    assert!(Listener::start_in(&dir.0, &data, tx, || {}).is_none());
}

#[cfg(unix)]
#[test]
fn the_socket_is_private() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Temp::new("mode");
    let data = dir.0.join("data");
    let (tx, _rx) = channel();
    let _listener = Listener::start_in(&dir.0, &data, tx, || {}).unwrap();
    let socket = dir.0.join(format!("{}.sock", channel_name(&data)));
    let mode = std::fs::metadata(socket).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn a_launch_that_hands_its_files_over_leaves_the_logs_alone() {
    let dir = Temp::new("handoff-log");
    let data = dir.0.join("data");
    let logs = dir.0.join("logs");
    std::fs::create_dir_all(&logs).unwrap();
    std::fs::write(logs.join("slam.log"), "the running game").unwrap();
    let open_log = || crate::logging::rotate(&logs, 5).unwrap();
    let (tx, _rx) = channel();
    let listener = Listener::start_in(&dir.0, &data, tx, || {}).expect("listener starts");
    let file = vec![dir.0.join("skin.osk")];
    // Files opened one after another, as Explorer starts a process for each.
    for _ in 0..6 {
        assert_eq!(
            forward_or_open_log(&dir.0, Some(&data), &file, open_log),
            None
        );
    }
    let left: Vec<_> = std::fs::read_dir(&logs)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(left, ["slam.log"]);
    assert_eq!(
        std::fs::read_to_string(logs.join("slam.log")).unwrap(),
        "the running game"
    );
    // With no game to take them, this launch is the game and opens its log.
    drop(listener);
    assert_eq!(
        forward_or_open_log(&dir.0, Some(&data), &file, open_log),
        Some(())
    );
    assert!(logs.join("slam.1.log").exists());
    // Without files there is nothing to hand over.
    assert_eq!(forward_or_open_log(&dir.0, Some(&data), &[], || 7), Some(7));
}
/// A launch that finds the channel taken by a game that opened it a moment ago cannot listen
/// itself, but hands its files to that game: it leaves instead of opening a second window.
#[test]
fn a_late_launch_finds_the_channel_taken_and_hands_its_files_over() {
    let dir = std::env::temp_dir().join(format!("slam-inst-late-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let data = dir.join("data");
    let (tx, rx) = std::sync::mpsc::channel();
    let _first = Listener::start_in(&dir, &data, tx, || {}).expect("the first game listens");
    let (late_tx, _late_rx) = std::sync::mpsc::channel();
    assert!(Listener::start_in(&dir, &data, late_tx, || {}).is_none());
    let file = vec![dir.join("skin.osk")];
    assert!(try_forward_in(&dir, &data, &file));
    let got = rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("the first game gets the file");
    assert_eq!(got.file_name(), file[0].file_name());
    let _ = std::fs::remove_dir_all(&dir);
}
