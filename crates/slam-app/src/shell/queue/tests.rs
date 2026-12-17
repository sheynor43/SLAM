use super::tests_support::library;
use super::*;

fn entry(n: u64) -> Entry {
    Entry {
        at: (n as usize, 0),
        key: n,
    }
}

fn keys(queue: &Queue) -> Vec<u64> {
    queue.iter().map(|e| e.key).collect()
}

fn filled(n: u64) -> Queue {
    let mut queue = Queue::default();
    for i in 0..n {
        assert!(queue.push_back(entry(i)));
    }
    queue
}

#[test]
fn add_and_play_next_order() {
    let mut queue = filled(3);
    assert!(queue.play_next(entry(9)));
    assert_eq!(keys(&queue), [9, 0, 1, 2]);
    assert_eq!(queue.take_next().map(|e| e.key), Some(9));
    assert_eq!(queue.take_next().map(|e| e.key), Some(0));
    assert_eq!(queue.len(), 2);
}

#[test]
fn remove_and_bounds() {
    let mut queue = filled(3);
    assert!(queue.remove(1));
    assert_eq!(keys(&queue), [0, 2]);
    assert!(!queue.remove(5));
}

#[test]
fn move_in_both_directions() {
    let mut queue = filled(4);
    assert!(queue.move_item(0, 2));
    assert_eq!(keys(&queue), [1, 2, 0, 3]);
    assert!(queue.move_item(3, 0));
    assert_eq!(keys(&queue), [3, 1, 2, 0]);
    assert!(!queue.move_item(0, 4));
    assert!(!queue.move_item(4, 0));
    assert!(queue.move_item(1, 1));
    assert_eq!(keys(&queue), [3, 1, 2, 0]);
}

#[test]
fn shuffle_keeps_the_entries() {
    let mut queue = filled(20);
    let mut rng = 0x1234_5678_9abc_def1;
    queue.shuffle(&mut rng);
    let mut shuffled = keys(&queue);
    assert_ne!(shuffled, (0..20).collect::<Vec<_>>());
    shuffled.sort_unstable();
    assert_eq!(shuffled, (0..20).collect::<Vec<_>>());
}

#[test]
fn clear_and_take_from_empty() {
    let mut queue = filled(3);
    queue.clear();
    assert!(queue.is_empty());
    assert_eq!(queue.take_next(), None);
}

#[test]
fn capacity_is_bounded() {
    let mut queue = filled(CAPACITY as u64);
    assert!(!queue.push_back(entry(1)));
    assert!(!queue.play_next(entry(1)));
    assert_eq!(queue.len(), CAPACITY);
}

#[test]
fn take_next_does_not_reallocate() {
    let mut queue = filled(10);
    let capacity = queue.items.capacity();
    while queue.take_next().is_some() {}
    assert_eq!(queue.items.capacity(), capacity);
}

#[test]
fn keys_do_not_depend_on_the_songs_folder() {
    let a = track_key(Path::new("/one/songs/set 1/map.osu"));
    let b = track_key(Path::new("/x/y/set 1/map.osu"));
    assert_eq!(a, b);
    assert_eq!(a, key_of_text("set 1/map.osu"));
    assert_ne!(a, track_key(Path::new("/songs/set 2/map.osu")));
}

#[test]
fn republish_follows_moved_files_and_drops_missing_ones() {
    let before = library(&[("a", &["1.osu", "2.osu"]), ("b", &["3.osu"])]);
    let mut queue = Queue::default();
    for (set, difficulty) in [(0, 1), (1, 0), (0, 0)] {
        assert!(queue.push_back(entry_at(&before, set, difficulty).unwrap()));
    }
    // `b` now comes first and `a/1.osu` is gone.
    let after = library(&[("b", &["3.osu"]), ("a", &["2.osu"])]);
    queue.republish(&after);
    let at: Vec<_> = queue.iter().map(|e| e.at).collect();
    assert_eq!(at, [(1, 0), (0, 0)]);
}

#[test]
fn republish_of_the_same_library_changes_nothing() {
    let files = library(&[("a", &["1.osu"]), ("b", &["2.osu"])]);
    let mut queue = Queue::default();
    queue.push_back(entry_at(&files, 1, 0).unwrap());
    queue.republish(&files);
    assert_eq!(queue.get(0).map(|e| e.at), Some((1, 0)));
}
