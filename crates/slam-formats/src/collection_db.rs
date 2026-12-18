//! Reader and writer for osu!stable `collection.db`.
//!
//! Layout (little-endian): `i32` version, `i32` collection count, then per collection an osu
//! string name, an `i32` beatmap count and that many osu strings (beatmap MD5 hex digests).
//! An osu string is `0x00` (null) or `0x0b` + ULEB128 byte length + UTF-8 bytes.

use thiserror::Error;

/// A parsed `collection.db`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CollectionDb {
    /// File version (a date such as `20150203`).
    pub version: i32,
    /// Collections in file order.
    pub collections: Vec<Collection>,
}

/// One named collection of beatmaps.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Collection {
    /// Collection name (a null string reads as empty).
    pub name: String,
    /// MD5 hashes of the member beatmaps, in file order.
    pub beatmap_md5s: Vec<String>,
}

/// Why a `collection.db` could not be parsed.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CollectionDbError {
    /// The data ended before a field was complete.
    #[error("collection.db is truncated at byte {offset}")]
    Truncated {
        /// Offset where more data was expected.
        offset: usize,
    },
    /// A string started with a byte other than `0x00` or `0x0b`.
    #[error("invalid string marker 0x{marker:02x} at byte {offset}")]
    BadStringMarker {
        /// The offending byte.
        marker: u8,
        /// Its offset.
        offset: usize,
    },
    /// A string length prefix was malformed (too long to be a valid ULEB128 length).
    #[error("invalid string length at byte {offset}")]
    BadLength {
        /// Offset of the length prefix.
        offset: usize,
    },
    /// A string was not valid UTF-8.
    #[error("string at byte {offset} is not valid UTF-8")]
    BadUtf8 {
        /// Offset of the string bytes.
        offset: usize,
    },
    /// A declared count is negative or larger than the remaining data could hold.
    #[error("implausible count {count} at byte {offset}")]
    BadCount {
        /// The declared count.
        count: i32,
        /// Offset of the count field.
        offset: usize,
    },
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], CollectionDbError> {
        let end = self
            .pos
            .checked_add(n)
            .filter(|&e| e <= self.data.len())
            .ok_or(CollectionDbError::Truncated { offset: self.pos })?;
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn byte(&mut self) -> Result<u8, CollectionDbError> {
        Ok(self.take(1)?[0])
    }

    fn i32(&mut self) -> Result<i32, CollectionDbError> {
        let b = self.take(4)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// A count of items that each occupy at least `min_bytes` bytes, so it cannot exceed
    /// the bytes left divided by that: a hostile count cannot reserve more items than the
    /// file could hold.
    fn count(&mut self, min_bytes: usize) -> Result<usize, CollectionDbError> {
        let offset = self.pos;
        let count = self.i32()?;
        let room = (self.data.len() - self.pos) / min_bytes.max(1);
        usize::try_from(count)
            .ok()
            .filter(|&n| n <= room)
            .ok_or(CollectionDbError::BadCount { count, offset })
    }

    fn uleb128(&mut self) -> Result<usize, CollectionDbError> {
        let offset = self.pos;
        let mut value: u64 = 0;
        for i in 0..5 {
            let b = self.byte()?;
            // .NET's `Read7BitEncodedInt`: the fifth byte holds the top four bits of an
            // `i32` and no more.
            if i == 4 && b > 0x07 {
                return Err(CollectionDbError::BadLength { offset });
            }
            value |= u64::from(b & 0x7f) << (7 * i);
            if b & 0x80 == 0 {
                return usize::try_from(value).map_err(|_| CollectionDbError::BadLength { offset });
            }
        }
        Err(CollectionDbError::BadLength { offset })
    }

    fn string(&mut self) -> Result<String, CollectionDbError> {
        let marker_offset = self.pos;
        match self.byte()? {
            0x00 => Ok(String::new()),
            0x0b => {
                let len = self.uleb128()?;
                let offset = self.pos;
                let bytes = self.take(len)?;
                std::str::from_utf8(bytes)
                    .map(str::to_owned)
                    .map_err(|_| CollectionDbError::BadUtf8 { offset })
            }
            marker => Err(CollectionDbError::BadStringMarker {
                marker,
                offset: marker_offset,
            }),
        }
    }
}

/// Parses the bytes of a `collection.db`.
///
/// Trailing bytes after the last collection are ignored. Declared counts that cannot fit in
/// the remaining data are rejected before anything is allocated for them.
pub fn parse(bytes: &[u8]) -> Result<CollectionDb, CollectionDbError> {
    let mut r = Reader {
        data: bytes,
        pos: 0,
    };
    let version = r.i32()?;
    // A collection is at least a null name and its count: 5 bytes.
    let n = r.count(5)?;
    let mut collections = Vec::with_capacity(n);
    for _ in 0..n {
        let name = r.string()?;
        // A hash is at least a null string: 1 byte.
        let m = r.count(1)?;
        let mut beatmap_md5s = Vec::with_capacity(m);
        for _ in 0..m {
            beatmap_md5s.push(r.string()?);
        }
        collections.push(Collection { name, beatmap_md5s });
    }
    Ok(CollectionDb {
        version,
        collections,
    })
}

fn write_string(out: &mut Vec<u8>, s: &str) {
    out.push(0x0b);
    let mut len = s.len();
    while len >= 0x80 {
        out.push((len & 0x7f) as u8 | 0x80);
        len >>= 7;
    }
    out.push(len as u8);
    out.extend_from_slice(s.as_bytes());
}

fn count_i32(len: usize) -> i32 {
    // The format's counts are `i32`: more items cannot be written (see `encode`'s panics).
    i32::try_from(len).expect("a collection.db count fits in an i32")
}

/// Serializes a [`CollectionDb`] in the stable format. Empty strings are written as a
/// zero-length string (`0x0b 0x00`), which stable reads back as empty.
///
/// # Panics
/// When there are more than `i32::MAX` collections or hashes in one collection, which the
/// format cannot hold.
pub fn encode(db: &CollectionDb) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&db.version.to_le_bytes());
    out.extend_from_slice(&count_i32(db.collections.len()).to_le_bytes());
    for c in &db.collections {
        write_string(&mut out, &c.name);
        out.extend_from_slice(&count_i32(c.beatmap_md5s.len()).to_le_bytes());
        for md5 in &c.beatmap_md5s {
            write_string(&mut out, md5);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> CollectionDb {
        CollectionDb {
            version: 20250320,
            collections: vec![
                Collection {
                    name: "Farm".into(),
                    beatmap_md5s: vec!["a".repeat(32), "b".repeat(32)],
                },
                Collection {
                    name: "Пустая".into(),
                    beatmap_md5s: vec![],
                },
            ],
        }
    }

    #[test]
    fn round_trip() {
        let db = sample();
        assert_eq!(parse(&encode(&db)).unwrap(), db);
    }

    #[test]
    fn empty_file() {
        let db = CollectionDb {
            version: 20150203,
            collections: vec![],
        };
        let bytes = encode(&db);
        assert_eq!(bytes.len(), 8);
        assert_eq!(parse(&bytes).unwrap(), db);
    }

    #[test]
    fn null_name_reads_as_empty() {
        let mut b = Vec::new();
        b.extend_from_slice(&20150203i32.to_le_bytes());
        b.extend_from_slice(&1i32.to_le_bytes());
        b.push(0x00);
        b.extend_from_slice(&0i32.to_le_bytes());
        let db = parse(&b).unwrap();
        assert_eq!(db.collections[0].name, "");
    }

    #[test]
    fn multibyte_names() {
        let db = CollectionDb {
            version: 1,
            collections: vec![
                Collection {
                    name: "コレクション".into(),
                    beatmap_md5s: vec![],
                },
                Collection {
                    name: "Привет".into(),
                    beatmap_md5s: vec![],
                },
            ],
        };
        assert_eq!(parse(&encode(&db)).unwrap(), db);
    }

    #[test]
    fn long_string_uses_multibyte_length() {
        let db = CollectionDb {
            version: 1,
            collections: vec![Collection {
                name: "x".repeat(300),
                beatmap_md5s: vec![],
            }],
        };
        let bytes = encode(&db);
        // The name's marker right after the version and the count, length 300 = 0xAC 0x02.
        assert_eq!(&bytes[8..11], &[0x0b, 0xac, 0x02]);
        assert_eq!(parse(&bytes).unwrap(), db);
    }

    #[test]
    fn every_truncation_is_an_error() {
        let bytes = encode(&sample());
        for len in 0..bytes.len() {
            assert!(parse(&bytes[..len]).is_err(), "len {len}");
        }
    }

    #[test]
    fn huge_count_is_rejected_cheaply() {
        let mut b = Vec::new();
        b.extend_from_slice(&1i32.to_le_bytes());
        b.extend_from_slice(&i32::MAX.to_le_bytes());
        assert!(matches!(parse(&b), Err(CollectionDbError::BadCount { .. })));

        let mut b = Vec::new();
        b.extend_from_slice(&1i32.to_le_bytes());
        b.extend_from_slice(&1i32.to_le_bytes());
        b.push(0x00);
        b.extend_from_slice(&i32::MAX.to_le_bytes());
        assert!(matches!(parse(&b), Err(CollectionDbError::BadCount { .. })));
    }

    #[test]
    fn negative_count_is_rejected() {
        let mut b = Vec::new();
        b.extend_from_slice(&1i32.to_le_bytes());
        b.extend_from_slice(&(-1i32).to_le_bytes());
        assert!(matches!(parse(&b), Err(CollectionDbError::BadCount { .. })));
    }

    #[test]
    fn bad_marker_and_utf8() {
        let mut b = Vec::new();
        b.extend_from_slice(&1i32.to_le_bytes());
        b.extend_from_slice(&1i32.to_le_bytes());
        b.push(0x05);
        // Room for one collection, so the count passes and the marker is read.
        b.extend_from_slice(&0i32.to_le_bytes());
        assert!(matches!(
            parse(&b),
            Err(CollectionDbError::BadStringMarker { marker: 5, .. })
        ));

        let mut b = Vec::new();
        b.extend_from_slice(&1i32.to_le_bytes());
        b.extend_from_slice(&1i32.to_le_bytes());
        b.extend_from_slice(&[0x0b, 0x02, 0xff, 0xfe]);
        b.extend_from_slice(&0i32.to_le_bytes());
        assert!(matches!(parse(&b), Err(CollectionDbError::BadUtf8 { .. })));
    }

    #[test]
    fn overlong_length_prefix() {
        let mut b = Vec::new();
        b.extend_from_slice(&1i32.to_le_bytes());
        b.extend_from_slice(&1i32.to_le_bytes());
        b.extend_from_slice(&[0x0b, 0x80, 0x80, 0x80, 0x80, 0x80, 0x01]);
        assert!(matches!(
            parse(&b),
            Err(CollectionDbError::BadLength { .. })
        ));
    }

    #[test]
    fn a_length_past_an_i32_is_bad_like_dotnets_reader() {
        let mut b = Vec::new();
        b.extend_from_slice(&1i32.to_le_bytes());
        b.extend_from_slice(&1i32.to_le_bytes());
        // Five bytes whose last carries more than the top four bits of an i32.
        b.extend_from_slice(&[0x0b, 0xff, 0xff, 0xff, 0xff, 0x08]);
        assert!(matches!(
            parse(&b),
            Err(CollectionDbError::BadLength { .. })
        ));
    }

    #[test]
    fn a_collection_count_is_bounded_by_the_smallest_collection() {
        // Ten bytes after the count hold at most two collections of five bytes.
        let mut b = Vec::new();
        b.extend_from_slice(&1i32.to_le_bytes());
        b.extend_from_slice(&3i32.to_le_bytes());
        b.extend_from_slice(&[0u8; 10]);
        assert!(matches!(
            parse(&b),
            Err(CollectionDbError::BadCount { count: 3, .. })
        ));
    }
}
