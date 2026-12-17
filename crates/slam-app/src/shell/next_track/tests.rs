use std::path::PathBuf;

use super::*;
use crate::playlists::{MapRef, Playlist};
use crate::shell::queue::tests_support::library;
use crate::songs::SongFile;

type Files = Vec<Box<[SongFile]>>;

fn files() -> Files {
    library(&[
        ("a", &["1.osu"]),
        ("b", &["2.osu"]),
        ("c", &["3.osu"]),
        ("d", &["4.osu"]),
    ])
}

fn playlist(paths: &[&str]) -> Playlists {
    Playlists::in_memory(vec![Playlist {
        name: "P".into(),
        maps: paths
            .iter()
            .map(|path| MapRef {
                md5: None,
                path: (*path).into(),
            })
            .collect(),
    }])
}

fn library_pick(_: &mut u64) -> Option<Picked> {
    Some(Picked {
        path: PathBuf::from("library"),
        preview_ms: 0,
        at: (99, 0),
    })
}

/// A picker following a playlist with these settings.
fn follower(
    files: &Files,
    maps: &[&str],
    shuffle: bool,
    repeat: Repeat,
    rng: &mut u64,
) -> NextTrack {
    let mut next = NextTrack::new(playlist(maps));
    next.sync(files, shuffle, repeat, Some("P"), rng);
    next
}

/// The sets of the next `n` picks; 99 is the library.
fn picks(
    next: &mut NextTrack,
    files: &Files,
    rng: &mut u64,
    n: usize,
    current: Option<(usize, usize)>,
    ended: bool,
) -> Vec<usize> {
    let repeat_of = current
        .filter(|_| ended)
        .and_then(|at| picked_at(files, at));
    (0..n)
        .map(|_| {
            let picked = next
                .pick(files, rng, repeat_of.as_ref(), library_pick)
                .unwrap();
            next.commit_pick();
            picked.at.0
        })
        .collect()
}

const ALL: [&str; 4] = ["a/1.osu", "b/2.osu", "c/3.osu", "d/4.osu"];

#[test]
fn without_queue_or_source_the_library_picks() {
    let files = files();
    let mut rng = 7;
    let mut next = NextTrack::default();
    next.sync(&files, false, Repeat::Off, None, &mut rng);
    assert_eq!(picks(&mut next, &files, &mut rng, 2, None, false), [99, 99]);
}

#[test]
fn the_queue_goes_before_the_source_in_order() {
    let files = files();
    let mut rng = 7;
    let mut next = follower(&files, &ALL, false, Repeat::Off, &mut rng);
    next.apply(
        PlayerCommand::QueueAdd {
            set: 3,
            difficulty: 0,
        },
        &files,
        &mut rng,
        None,
    );
    next.apply(
        PlayerCommand::QueueAdd {
            set: 2,
            difficulty: 0,
        },
        &files,
        &mut rng,
        None,
    );
    next.apply(
        PlayerCommand::QueuePlayNext {
            set: 1,
            difficulty: 0,
        },
        &files,
        &mut rng,
        None,
    );
    // Queue: b, d, c; then the playlist from its start.
    assert_eq!(
        picks(&mut next, &files, &mut rng, 5, None, false),
        [1, 3, 2, 0, 1]
    );
}

#[test]
fn a_playlist_plays_in_order_then_the_library_when_repeat_is_off() {
    let files = files();
    let mut rng = 7;
    let mut next = follower(
        &files,
        &["b/2.osu", "d/4.osu"],
        false,
        Repeat::Off,
        &mut rng,
    );
    assert_eq!(
        picks(&mut next, &files, &mut rng, 5, None, false),
        [1, 3, 99, 99, 99]
    );
}

#[test]
fn repeat_all_loops_the_playlist() {
    let files = files();
    let mut rng = 7;
    let mut next = follower(
        &files,
        &["b/2.osu", "d/4.osu"],
        false,
        Repeat::All,
        &mut rng,
    );
    assert_eq!(
        picks(&mut next, &files, &mut rng, 5, None, false),
        [1, 3, 1, 3, 1]
    );
}

#[test]
fn shuffle_plays_every_map_once_per_round() {
    let files = files();
    let mut rng = 0x9e37_79b9_7f4a_7c15;
    let mut next = follower(&files, &ALL, true, Repeat::All, &mut rng);
    for _ in 0..3 {
        let mut round = picks(&mut next, &files, &mut rng, 4, None, false);
        round.sort_unstable();
        assert_eq!(round, [0, 1, 2, 3]);
    }
    // Without repeat the round ends in the library.
    let mut next = follower(&files, &ALL, true, Repeat::Off, &mut rng);
    let mut round = picks(&mut next, &files, &mut rng, 4, None, false);
    round.sort_unstable();
    assert_eq!(round, [0, 1, 2, 3]);
    assert_eq!(picks(&mut next, &files, &mut rng, 1, None, false), [99]);
}

#[test]
fn shuffle_is_deterministic_for_a_seed() {
    let files = files();
    let run = |seed: u64| {
        let mut rng = seed;
        let mut next = follower(&files, &ALL, true, Repeat::Off, &mut rng);
        picks(&mut next, &files, &mut rng, 4, None, false)
    };
    assert_eq!(run(5), run(5));
}

#[test]
fn repeat_one_restarts_the_track_that_ended_but_the_next_button_skips_it() {
    let files = files();
    let mut rng = 7;
    let mut next = follower(&files, &ALL, false, Repeat::One, &mut rng);
    let current = Some((2, 0));
    assert_eq!(
        picks(&mut next, &files, &mut rng, 3, current, true),
        [2, 2, 2]
    );
    // The playlist has not moved; a skip takes its first map.
    assert_eq!(
        picks(&mut next, &files, &mut rng, 2, current, false),
        [0, 1]
    );
    // Without a track there is nothing to repeat.
    assert_eq!(picks(&mut next, &files, &mut rng, 1, None, true), [2]);
}

#[test]
fn repeat_one_beats_the_queue_at_the_end_of_a_track_only() {
    let files = files();
    let mut rng = 7;
    let mut next = NextTrack::default();
    next.sync(&files, false, Repeat::One, None, &mut rng);
    next.apply(
        PlayerCommand::QueueAdd {
            set: 3,
            difficulty: 0,
        },
        &files,
        &mut rng,
        None,
    );
    assert_eq!(
        picks(&mut next, &files, &mut rng, 1, Some((1, 0)), true),
        [1]
    );
    assert_eq!(next.queue.len(), 1);
    assert_eq!(
        picks(&mut next, &files, &mut rng, 1, Some((1, 0)), false),
        [3]
    );
}

#[test]
fn unresolved_and_silent_maps_are_skipped() {
    let mut files = files();
    // `b` has no audio.
    let mut set = files[1].to_vec();
    set[0].audio = None;
    files[1] = set.into();
    let mut rng = 7;
    let mut next = follower(
        &files,
        &["gone/x.osu", "b/2.osu", "c/3.osu"],
        false,
        Repeat::Off,
        &mut rng,
    );
    assert_eq!(next.resolved_len(), 2);
    assert_eq!(picks(&mut next, &files, &mut rng, 2, None, false), [2, 99]);
}

#[test]
fn an_unknown_source_plays_the_library() {
    let files = files();
    let mut rng = 7;
    let mut next = NextTrack::new(playlist(&ALL));
    next.sync(&files, false, Repeat::All, Some("missing"), &mut rng);
    assert_eq!(picks(&mut next, &files, &mut rng, 2, None, false), [99, 99]);
}

#[test]
fn playing_a_playlist_replaces_the_queue_and_starts_it_over() {
    let files = files();
    let mut rng = 7;
    let mut next = follower(&files, &ALL, false, Repeat::Off, &mut rng);
    next.apply(
        PlayerCommand::QueueAdd {
            set: 3,
            difficulty: 0,
        },
        &files,
        &mut rng,
        None,
    );
    assert_eq!(picks(&mut next, &files, &mut rng, 2, None, false), [3, 0]);
    next.apply(
        PlayerCommand::QueueAdd {
            set: 3,
            difficulty: 0,
        },
        &files,
        &mut rng,
        None,
    );
    assert!(next.apply(PlayerCommand::PlayPlaylist, &files, &mut rng, Some("P")));
    assert!(next.queue.is_empty());
    assert_eq!(picks(&mut next, &files, &mut rng, 2, None, false), [0, 1]);
    // Without a playlist there is nothing to start.
    assert!(!next.apply(PlayerCommand::PlayPlaylist, &files, &mut rng, None));
}

#[test]
fn a_republished_library_keeps_the_round_and_follows_the_moved_maps() {
    let files = files();
    let mut rng = 7;
    let mut next = follower(&files, &ALL, false, Repeat::Off, &mut rng);
    assert_eq!(picks(&mut next, &files, &mut rng, 2, None, false), [0, 1]);
    // The same library published again (new ratings): the round goes on.
    let same = files.clone();
    next.sync(&same, false, Repeat::Off, Some("P"), &mut rng);
    assert_eq!(picks(&mut next, &same, &mut rng, 1, None, false), [2]);
    // A library in another order: the queue and the playlist find their maps.
    next.apply(
        PlayerCommand::QueueAdd {
            set: 0,
            difficulty: 0,
        },
        &same,
        &mut rng,
        None,
    );
    let reordered = library(&[
        ("d", &["4.osu"]),
        ("c", &["3.osu"]),
        ("b", &["2.osu"]),
        ("a", &["1.osu"]),
    ]);
    next.sync(&reordered, false, Repeat::Off, Some("P"), &mut rng);
    assert_eq!(next.queue.get(0).map(|e| e.at), Some((3, 0)));
    assert_eq!(next.resolved_len(), 4);
}

#[test]
fn playlist_commands_edit_the_playlists_and_report_a_renamed_source() {
    let files = files();
    let mut rng = 7;
    let mut next = follower(&files, &ALL[..1], false, Repeat::Off, &mut rng);
    next.apply(
        PlayerCommand::QueueAdd {
            set: 1,
            difficulty: 0,
        },
        &files,
        &mut rng,
        None,
    );
    next.apply(
        PlayerCommand::PlaylistFromQueue { name: "Q".into() },
        &files,
        &mut rng,
        None,
    );
    assert_eq!(next.playlists.get(1).map(|p| p.name.as_str()), Some("Q"));
    assert_eq!(next.playlists.get(1).map(|p| p.maps.len()), Some(1));
    assert_eq!(
        next.playlists.get(1).map(|p| p.maps[0].path.as_str()),
        Some("b/2.osu")
    );
    next.apply(
        PlayerCommand::PlaylistAddMap {
            index: 0,
            set: 2,
            difficulty: 0,
        },
        &files,
        &mut rng,
        None,
    );
    assert_eq!(next.resolved_len(), 2);
    next.apply(
        PlayerCommand::PlaylistRemoveMap { index: 0, map: 0 },
        &files,
        &mut rng,
        None,
    );
    assert_eq!(next.resolved_len(), 1);
    next.apply(
        PlayerCommand::PlaylistRename {
            index: 0,
            name: "Renamed".into(),
        },
        &files,
        &mut rng,
        None,
    );
    assert_eq!(next.take_source_change(), Some(Some("Renamed".into())));
    assert_eq!(next.source(), Some("Renamed"));
    next.apply(PlayerCommand::PlaylistDelete(0), &files, &mut rng, None);
    assert_eq!(next.take_source_change(), Some(None));
    assert_eq!(next.source(), None);
    next.apply(
        PlayerCommand::PlaylistCreate { name: "Q".into() },
        &files,
        &mut rng,
        None,
    );
    assert_eq!(
        next.playlists.get(1).map(|p| p.name.as_str()),
        Some("Q (2)")
    );
}

#[test]
fn queue_commands_move_remove_shuffle_and_clear() {
    let files = files();
    let mut rng = 7;
    let mut next = NextTrack::default();
    for set in 0..4 {
        next.apply(
            PlayerCommand::QueueAdd { set, difficulty: 0 },
            &files,
            &mut rng,
            None,
        );
    }
    next.apply(
        PlayerCommand::QueueMove { from: 3, to: 0 },
        &files,
        &mut rng,
        None,
    );
    next.apply(PlayerCommand::QueueRemove(1), &files, &mut rng, None);
    let sets: Vec<_> = next.queue.iter().map(|e| e.at.0).collect();
    assert_eq!(sets, [3, 1, 2]);
    next.apply(PlayerCommand::QueueShuffle, &files, &mut rng, None);
    assert_eq!(next.queue.len(), 3);
    next.apply(PlayerCommand::QueueClear, &files, &mut rng, None);
    assert!(next.queue.is_empty());
}

#[test]
fn adding_a_map_to_a_playlist_stores_its_path_without_reading_the_file() {
    let files = files();
    let mut rng = 3;
    let mut next = NextTrack::new(playlist(&[]));
    let revision = next.revision();
    // The paths of the test library are not on disk: nothing is read, and no hash is made.
    next.apply(
        PlayerCommand::PlaylistAddMap {
            index: 0,
            set: 1,
            difficulty: 0,
        },
        &files,
        &mut rng,
        None,
    );
    let map = &next.playlists.get(0).unwrap().maps[0];
    assert_eq!(map.md5, None);
    assert_eq!(map.path, "b/2.osu");
    assert!(next.revision() > revision);
}

#[test]
fn the_revision_grows_with_what_the_popup_shows() {
    let files = files();
    let mut rng = 3;
    let mut next = NextTrack::default();
    next.sync(&files, false, Repeat::Off, None, &mut rng);
    let base = next.revision();
    // The same settings again: no change.
    next.sync(&files, false, Repeat::Off, None, &mut rng);
    assert_eq!(next.revision(), base);
    next.sync(&files, true, Repeat::Off, None, &mut rng);
    let shuffled = next.revision();
    assert!(shuffled > base);
    next.sync(&files, true, Repeat::All, None, &mut rng);
    assert!(next.revision() > shuffled);
    // Taking a queued track for the music changes the queue.
    next.apply(
        PlayerCommand::QueueAdd {
            set: 0,
            difficulty: 0,
        },
        &files,
        &mut rng,
        None,
    );
    let queued = next.revision();
    next.pick(&files, &mut rng, None, library_pick).unwrap();
    next.commit_pick();
    assert!(next.revision() > queued);
}

#[test]
fn a_refused_start_leaves_the_queue_entry_and_the_playlist_place() {
    let files = files();
    let mut rng = 7;
    let mut next = follower(&files, &ALL, false, Repeat::Off, &mut rng);
    next.apply(
        PlayerCommand::QueueAdd {
            set: 3,
            difficulty: 0,
        },
        &files,
        &mut rng,
        None,
    );
    // The queue's entry: looked at, refused, still there, then taken.
    let picked = next.pick(&files, &mut rng, None, library_pick).unwrap();
    assert_eq!(picked.at.0, 3);
    next.abort_pick();
    assert_eq!(next.queue.len(), 1);
    next.pick(&files, &mut rng, None, library_pick).unwrap();
    next.commit_pick();
    assert_eq!(next.queue.len(), 0);
    // The playlist's place moves only on a commit.
    let first = next.pick(&files, &mut rng, None, library_pick).unwrap();
    next.abort_pick();
    let again = next.pick(&files, &mut rng, None, library_pick).unwrap();
    assert_eq!(first.at, again.at);
    next.commit_pick();
    let second = next.pick(&files, &mut rng, None, library_pick).unwrap();
    assert_ne!(first.at, second.at);
}

#[test]
fn repeat_one_repeats_the_track_that_ended_not_a_library_place() {
    let files = files();
    let mut rng = 7;
    let mut next = follower(&files, &ALL, false, Repeat::One, &mut rng);
    // A song select preview the menu kept playing: not at any place the picker knows.
    let preview = Picked {
        path: PathBuf::from("/songs/gone/a.mp3"),
        preview_ms: 1_000,
        at: (42, 0),
    };
    let again = next
        .pick(&files, &mut rng, Some(&preview), library_pick)
        .unwrap();
    assert_eq!(again, preview);
    // Without an ended track (a skip) the source goes on.
    let skipped = next.pick(&files, &mut rng, None, library_pick).unwrap();
    assert_ne!(skipped.at, preview.at);
}

#[test]
fn the_collage_index_follows_the_library_not_the_model() {
    let files = files();
    let mut rng = 7;
    let mut next = NextTrack::default();
    next.sync(&files, false, Repeat::Off, None, &mut rng);
    assert!(next.key_index.is_none(), "no playlists, no index");
    let mut next = follower(&files, &ALL, false, Repeat::Off, &mut rng);
    assert!(next.key_index.is_some());
    let before = next.collages(&files);
    assert_eq!(before[0].1, 4);
    // Changing the model does not rebuild it.
    let at = next.key_index.as_ref().map(|index| index as *const _);
    next.apply(PlayerCommand::QueueClear, &files, &mut rng, None);
    next.sync(&files, false, Repeat::All, Some("P"), &mut rng);
    assert_eq!(next.key_index.as_ref().map(|index| index as *const _), at);
    assert_eq!(next.collages(&files), before);
    // A library published anew makes it again.
    let other = library(&[("a", &["1.osu"])]);
    next.sync(&other, false, Repeat::All, Some("P"), &mut rng);
    assert_eq!(next.key_index.as_ref().map(HashMap::len), Some(1));
}

fn paths(next: &NextTrack, index: usize) -> Vec<String> {
    next.playlists
        .get(index)
        .unwrap()
        .maps
        .iter()
        .map(|m| m.path.clone())
        .collect()
}

#[test]
fn playlist_commands_remove_at_move_and_never_add_twice() {
    let files = files();
    let mut rng = 7;
    let mut next = NextTrack::new(playlist(&["a/1.osu", "b/2.osu", "c/3.osu"]));
    next.sync(&files, false, Repeat::Off, None, &mut rng);
    let mut add = |next: &mut NextTrack, set| {
        next.apply(
            PlayerCommand::PlaylistAddMap {
                index: 0,
                set,
                difficulty: 0,
            },
            &files,
            &mut rng,
            None,
        )
    };
    // A map the playlist has already (by path) is not added again; a new one is.
    add(&mut next, 1);
    assert_eq!(paths(&next, 0).len(), 3);
    add(&mut next, 3);
    assert_eq!(
        paths(&next, 0),
        ["a/1.osu", "b/2.osu", "c/3.osu", "d/4.osu"]
    );
    next.apply(
        PlayerCommand::PlaylistMove {
            index: 0,
            from: 3,
            to: 0,
        },
        &files,
        &mut rng,
        None,
    );
    assert_eq!(
        paths(&next, 0),
        ["d/4.osu", "a/1.osu", "b/2.osu", "c/3.osu"]
    );
    next.apply(
        PlayerCommand::PlaylistRemoveMap { index: 0, map: 1 },
        &files,
        &mut rng,
        None,
    );
    assert_eq!(paths(&next, 0), ["d/4.osu", "b/2.osu", "c/3.osu"]);
    // Outside the playlist: nothing happens.
    next.apply(
        PlayerCommand::PlaylistMove {
            index: 0,
            from: 5,
            to: 0,
        },
        &files,
        &mut rng,
        None,
    );
    next.apply(
        PlayerCommand::PlaylistRemoveMap { index: 0, map: 9 },
        &files,
        &mut rng,
        None,
    );
    assert_eq!(paths(&next, 0), ["d/4.osu", "b/2.osu", "c/3.osu"]);
}

#[test]
fn a_playlist_is_created_with_a_track_and_its_maps_resolve_in_order() {
    let files = files();
    let mut rng = 7;
    let mut next = NextTrack::default();
    next.sync(&files, false, Repeat::Off, None, &mut rng);
    next.apply(
        PlayerCommand::PlaylistCreateWith {
            name: "Mine".into(),
            set: 2,
            difficulty: 0,
        },
        &files,
        &mut rng,
        None,
    );
    assert_eq!(next.playlists.get(0).unwrap().name, "Mine");
    assert_eq!(paths(&next, 0), ["c/3.osu"]);
    let lists = next.track_lists(&files);
    assert_eq!(lists, vec![vec![Some((2, 0))]]);
}

#[test]
fn turning_repeat_all_on_after_the_playlist_ran_out_loops_it_again() {
    let files = files();
    let mut rng = 7;
    let mut next = follower(
        &files,
        &["b/2.osu", "d/4.osu"],
        false,
        Repeat::Off,
        &mut rng,
    );
    assert_eq!(
        picks(&mut next, &files, &mut rng, 3, None, false),
        [1, 3, 99]
    );
    next.sync(&files, false, Repeat::All, Some("P"), &mut rng);
    assert_eq!(
        picks(&mut next, &files, &mut rng, 3, None, false),
        [1, 3, 1]
    );
}

#[test]
fn without_playlists_no_track_lists_are_built() {
    let files = files();
    let mut rng = 7;
    let mut next = NextTrack::new(Playlists::in_memory(Vec::new()));
    next.sync(&files, false, Repeat::Off, None, &mut rng);
    assert!(next.track_lists(&files).is_empty());
    assert!(next.collages(&files).is_empty());
}
