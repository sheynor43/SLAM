//! Real PipeWire output stream. Needs a running PipeWire server and plays a quiet tone
//! for about a second, so it is ignored by default:
//! build the plugin first (ADR-0205), then
//! `cargo build -p slam-audio-pw && cargo test -p slam-audio --test pipewire -- --ignored`.
//! Allocations inside the plugin (its own copy of the allocator) are not counted here;
//! `slam-audio-pw/tests/process_no_alloc.rs` checks those.
#![cfg(target_os = "linux")]

mod common;

use slam_audio::{Backend, StreamConfig};

slam_testkit::install_counting_allocator!();

#[test]
#[ignore = "needs a running PipeWire server"]
fn pipewire_stream_plays_without_allocating() {
    let devices = slam_audio::devices(Backend::PipeWire).expect("listing devices");
    assert!(!devices.is_empty(), "no Audio/Sink nodes");

    let (checker, shared) = common::Checker::new();
    let stream = slam_audio::open_output(
        Backend::PipeWire,
        StreamConfig {
            name: "SLAM test".to_owned(),
            ..StreamConfig::default()
        },
        Box::new(checker),
    )
    .expect("opening the stream");
    assert_eq!(stream.config().sample_rate, 48_000);
    common::play_and_check(stream, &shared);
}

#[test]
#[ignore = "needs a running PipeWire server"]
fn pipewire_reports_the_graph_rate() {
    let rate = slam_audio::device_rate(Backend::PipeWire, None).expect("reading the rate");
    let rate = rate.expect("the settings metadata has clock.rate");
    assert!((8_000..=384_000).contains(&rate), "{rate}");
    eprintln!("graph rate {rate}");
}
