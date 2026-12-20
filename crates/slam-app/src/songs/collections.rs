//! The collections of osu!stable's `collection.db` (ADR-0210), read on the library thread and
//! matched to the listed difficulties by the MD5 of their `.osu` files.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use slam_formats::collection_db::{self, CollectionDb};
use slam_library::scan::BeatmapSetEntry;
use slam_ui::song_select::CollectionSet;

use super::difficulty_key;

/// Reads `collection.db` from the osu!stable folder that holds `songs` (the `Songs` folder's
/// parent). `None` when the file is missing or unreadable: the list then has only "all
/// beatmaps".
pub(super) fn read(songs: &Path) -> Option<CollectionDb> {
    let file = songs.parent()?.join("collection.db");
    let bytes = match std::fs::read(&file) {
        Ok(bytes) => bytes,
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!("collection.db: {e}");
            }
            return None;
        }
    };
    match collection_db::parse(&bytes) {
        Ok(db) => Some(db),
        Err(e) => {
            tracing::warn!("collection.db: {e}");
            None
        }
    }
}

/// An MD5 digest from its hex text (any case); `None` for anything else.
fn digest(hex: &str) -> Option<[u8; 16]> {
    let bytes = hex.trim().as_bytes();
    if bytes.len() != 32 {
        return None;
    }
    let nibble = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    let mut out = [0u8; 16];
    for (byte, pair) in out.iter_mut().zip(bytes.chunks(2)) {
        *byte = nibble(pair[0])? << 4 | nibble(pair[1])?;
    }
    Some(out)
}

/// The collections of `db` as the song select takes them: each with the keys of the listed
/// difficulties whose file MD5 it names. Beatmaps the library does not hold are dropped.
pub(super) fn match_sets(db: &CollectionDb, sets: &[BeatmapSetEntry]) -> Vec<CollectionSet> {
    let by_md5: HashMap<[u8; 16], u64> = sets
        .iter()
        .flat_map(|set| &set.difficulties)
        .map(|d| (d.md5, difficulty_key(&d.path)))
        .collect();
    db.collections
        .iter()
        .map(|collection| {
            let mut keys: Vec<u64> = collection
                .beatmap_md5s
                .iter()
                .filter_map(|hex| digest(hex))
                .filter_map(|md5| by_md5.get(&md5).copied())
                .collect();
            keys.sort_unstable();
            keys.dedup();
            CollectionSet {
                name: Arc::from(collection.name.as_str()),
                keys,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use slam_formats::collection_db::{Collection, encode};
    use slam_library::scan::{DifficultyEntry, DifficultyMetadata};
    use std::path::PathBuf;

    fn hex(md5: [u8; 16]) -> String {
        md5.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn set(dir: &str, md5s: &[[u8; 16]]) -> BeatmapSetEntry {
        BeatmapSetEntry {
            dir: PathBuf::from(dir),
            artist: String::new(),
            title: String::new(),
            creator: String::new(),
            artist_unicode: String::new(),
            title_unicode: String::new(),
            source: String::new(),
            tags: String::new(),
            difficulties: md5s
                .iter()
                .enumerate()
                .map(|(i, md5)| DifficultyEntry {
                    path: PathBuf::from(dir).join(format!("{i}.osu")),
                    version: i.to_string(),
                    overall_difficulty: 5.0,
                    approach_rate: 5.0,
                    circle_size: 4.0,
                    hp: 5.0,
                    background: None,
                    audio: String::new(),
                    preview_time: -1,
                    md5: *md5,
                    metadata: DifficultyMetadata::default(),
                })
                .collect(),
        }
    }

    #[test]
    fn digests_parse_in_any_case_and_reject_other_text() {
        let md5 = [0xab; 16];
        assert_eq!(digest(&hex(md5)), Some(md5));
        assert_eq!(digest(&hex(md5).to_uppercase()), Some(md5));
        assert_eq!(digest("abc"), None);
        assert_eq!(digest(&"zz".repeat(16)), None);
    }

    #[test]
    fn a_collection_maps_to_the_keys_of_the_difficulties_it_names() {
        let (a, b, c) = ([1u8; 16], [2u8; 16], [3u8; 16]);
        let sets = [set("one", &[a, b]), set("two", &[c])];
        let db = CollectionDb {
            version: 20_150_203,
            collections: vec![
                Collection {
                    name: "mixed".into(),
                    // `c` and `b`, a hash the library lacks, a repeat and garbage.
                    beatmap_md5s: vec![hex(c), hex(b), hex([9; 16]), hex(b), "not a hash".into()],
                },
                Collection {
                    name: "empty".into(),
                    beatmap_md5s: vec![],
                },
            ],
        };
        let sets_found = match_sets(&db, &sets);
        assert_eq!(sets_found.len(), 2);
        let mut expected = vec![
            difficulty_key(&sets[0].difficulties[1].path),
            difficulty_key(&sets[1].difficulties[0].path),
        ];
        expected.sort_unstable();
        assert_eq!(&*sets_found[0].name, "mixed");
        assert_eq!(sets_found[0].keys, expected);
        assert!(sets_found[1].keys.is_empty());
    }

    #[test]
    fn a_missing_or_broken_file_gives_no_collections() {
        let dir = std::env::temp_dir().join(format!("slam-coll-{}", std::process::id()));
        let songs = dir.join("Songs");
        std::fs::create_dir_all(&songs).unwrap();
        assert!(read(&songs).is_none());
        std::fs::write(dir.join("collection.db"), b"\x01").unwrap();
        assert!(read(&songs).is_none());
        let db = CollectionDb {
            version: 1,
            collections: vec![Collection {
                name: "x".into(),
                beatmap_md5s: vec![],
            }],
        };
        std::fs::write(dir.join("collection.db"), encode(&db)).unwrap();
        assert_eq!(read(&songs), Some(db));
        std::fs::remove_dir_all(&dir).ok();
    }
}
