//! The song select's search: the query the player types and the list of sets and
//! difficulties that match it.
//!
//! The query is parsed by [`super::query`] as osu!lazer's query language (ADR-0099). Each
//! difficulty is checked against it with its own fields; a set is shown when one of its
//! difficulties passes, and only the passing ones are listed under it.
//!
//! Case folding is done once off the update thread: [`SearchFields::new`] lowercases the
//! fields when the list is built. The query is lowercased the same way (per character, so
//! that both sides agree) into stack buffers when it changes.

use super::filter_bar::{FilterRules, GroupMode, SortMode};
use super::query::Criteria;
use super::{Row, SongList};

/// Bytes of the query the player can type.
pub const QUERY_CAPACITY: usize = 128;

/// Most words the filter looks at; the query cannot hold more (a word and a space take two
/// bytes of [`QUERY_CAPACITY`]).
const MAX_TERMS: usize = QUERY_CAPACITY / 2;

/// Bytes of the lowercased words. A lowercase form is at most one and a half times as long
/// as the character (`İ`), so the query's words fit; longer would be cut.
const TERM_BYTES: usize = QUERY_CAPACITY * 2;

/// The text the player typed: a fixed-capacity UTF-8 buffer, `Copy` so that the snapshot
/// carries it without allocating.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchQuery {
    bytes: [u8; QUERY_CAPACITY],
    len: u8,
}

impl Default for SearchQuery {
    fn default() -> SearchQuery {
        SearchQuery {
            bytes: [0; QUERY_CAPACITY],
            len: 0,
        }
    }
}

impl SearchQuery {
    pub fn as_str(&self) -> &str {
        // The buffer only ever holds whole characters.
        std::str::from_utf8(&self.bytes[..usize::from(self.len)]).unwrap_or("")
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Appends `c`; returns whether it fitted.
    pub fn push(&mut self, c: char) -> bool {
        let len = usize::from(self.len);
        let width = c.len_utf8();
        if len + width > QUERY_CAPACITY {
            return false;
        }
        c.encode_utf8(&mut self.bytes[len..]);
        self.len += width as u8;
        true
    }

    /// Removes the last character; returns whether there was one.
    pub fn pop(&mut self) -> bool {
        let Some(c) = self.as_str().chars().next_back() else {
            return false;
        };
        self.len -= c.len_utf8() as u8;
        true
    }

    /// Removes the trailing spaces and the word before them (Ctrl+Backspace); returns
    /// whether anything was removed.
    pub fn pop_word(&mut self) -> bool {
        let text = self.as_str();
        let words = text.trim_end();
        let start = words.trim_end_matches(|c: char| !c.is_whitespace()).len();
        let erased = start != text.len();
        self.len = start as u8;
        erased
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }

    /// Replaces the bytes `from..to` with `with`. Returns whether it did: the range must
    /// lie on character boundaries and the result fit the capacity.
    pub fn replace_range(&mut self, from: usize, to: usize, with: &str) -> bool {
        let len = usize::from(self.len);
        let text = self.as_str();
        if from > to
            || to > len
            || !text.is_char_boundary(from)
            || !text.is_char_boundary(to)
            || len - (to - from) + with.len() > QUERY_CAPACITY
        {
            return false;
        }
        let tail = len - to;
        let new_to = from + with.len();
        self.bytes.copy_within(to..len, new_to);
        self.bytes[from..new_to].copy_from_slice(with.as_bytes());
        self.len = (new_to + tail) as u8;
        true
    }
}

/// Calls `f` with the words of `query`, lowercased into stack buffers: what a search
/// matches as substrings of a lowercased text. Does not allocate.
pub(crate) fn with_terms<R>(query: &SearchQuery, f: impl FnOnce(&[&str]) -> R) -> R {
    let mut buf = [0u8; TERM_BYTES];
    let mut len = 0;
    let mut spans = [(0, 0); MAX_TERMS];
    let mut count = 0;
    let mut start = None;
    for c in query.as_str().chars().chain([' ']) {
        if c.is_whitespace() {
            if let Some(start) = start.take()
                && count < MAX_TERMS
            {
                spans[count] = (start, len);
                count += 1;
            }
            continue;
        }
        start.get_or_insert(len);
        for lower in c.to_lowercase() {
            let width = lower.len_utf8();
            if len + width <= TERM_BYTES {
                lower.encode_utf8(&mut buf[len..]);
                len += width;
            }
        }
    }
    let text = std::str::from_utf8(&buf[..len]).unwrap_or("");
    let mut terms = [""; MAX_TERMS];
    for (term, &(from, to)) in terms.iter_mut().zip(&spans[..count]) {
        *term = &text[from..to];
    }
    f(&terms[..count])
}

/// Calls `f` with each word of `query` lowercased, paired with the same word as read on the
/// other keyboard layout ([`crate::layout_swap`]): a word matches when either form does.
/// A word the swap leaves unchanged is paired with itself. Does not allocate.
pub(crate) fn with_term_pairs<R>(query: &SearchQuery, f: impl FnOnce(&[(&str, &str)]) -> R) -> R {
    with_terms(query, |terms| {
        // Swapped words are at most twice as long (Latin to Cyrillic).
        let mut buf = [0u8; TERM_BYTES * 2];
        let mut len = 0;
        let mut spans = [(0, 0); MAX_TERMS];
        for (span, term) in spans.iter_mut().zip(terms) {
            let swapped = crate::layout_swap::swap_into(term, &mut buf[len..]).len();
            // Shifted punctuation swaps to capitals; the texts searched are lowercase.
            lower_in_place(&mut buf[len..len + swapped]);
            *span = (len, len + swapped);
            len += swapped;
        }
        let text = std::str::from_utf8(&buf[..len]).unwrap_or("");
        let mut pairs = [("", ""); MAX_TERMS];
        for ((pair, term), &(from, to)) in pairs.iter_mut().zip(terms).zip(&spans) {
            *pair = (term, &text[from..to]);
        }
        f(&pairs[..terms.len()])
    })
}

/// Lowercases the UTF-8 text in `bytes` where the lowercase letter takes as many bytes
/// (ASCII and Cyrillic do); other characters are kept. Does not allocate.
fn lower_in_place(bytes: &mut [u8]) {
    let mut at = 0;
    while at < bytes.len() {
        let Some(c) = std::str::from_utf8(&bytes[at..])
            .ok()
            .and_then(|s| s.chars().next())
        else {
            return;
        };
        let width = c.len_utf8();
        let mut lower = c.to_lowercase();
        if let (Some(l), None) = (lower.next(), lower.next())
            && l.len_utf8() == width
        {
            l.encode_utf8(&mut bytes[at..at + width]);
        }
        at += width;
    }
}

/// The lowercased `fields` joined by `'\n'`: what a plain-word search over them looks in.
/// Allocates: call it off the update thread.
pub fn search_text(fields: &[&str]) -> String {
    let mut text = String::with_capacity(fields.iter().map(|f| f.len() + 1).sum());
    for (i, field) in fields.iter().enumerate() {
        if i > 0 {
            text.push('\n');
        }
        text.extend(field.chars().flat_map(char::to_lowercase));
    }
    text
}

/// A field of a difficulty the search looks at, in the order lazer tries them.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Beatmaps/BeatmapInfoExtensions.cs (Match)
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Beatmaps/BeatmapMetadataInfoExtensions.cs (Match)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Difficulty,
    Creator,
    Artist,
    ArtistUnicode,
    Title,
    TitleUnicode,
    Source,
    Tags,
}

impl Field {
    pub const ALL: [Field; 8] = [
        Field::Difficulty,
        Field::Creator,
        Field::Artist,
        Field::ArtistUnicode,
        Field::Title,
        Field::TitleUnicode,
        Field::Source,
        Field::Tags,
    ];
}

/// The text fields of one difficulty, by name, for [`SearchFields::new`].
#[derive(Clone, Copy, Debug, Default)]
pub struct SearchSource<'a> {
    pub difficulty: &'a str,
    pub creator: &'a str,
    pub artist: &'a str,
    pub artist_unicode: &'a str,
    pub title: &'a str,
    pub title_unicode: &'a str,
    pub source: &'a str,
    pub tags: &'a str,
}

/// A difficulty's [`Field`]s lowercased in one string.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchFields {
    text: String,
    /// Where each field ends in `text`, in [`Field::ALL`] order.
    ends: [u32; Field::ALL.len()],
}

impl SearchFields {
    /// Lowercases `source` per character. Allocates: call it off the update thread.
    pub fn new(source: SearchSource<'_>) -> SearchFields {
        let fields = [
            source.difficulty,
            source.creator,
            source.artist,
            source.artist_unicode,
            source.title,
            source.title_unicode,
            source.source,
            source.tags,
        ];
        let mut text = String::with_capacity(fields.iter().map(|f| f.len()).sum());
        let mut ends = [0; Field::ALL.len()];
        for (end, field) in ends.iter_mut().zip(fields) {
            text.extend(field.chars().flat_map(char::to_lowercase));
            *end = u32::try_from(text.len()).unwrap_or(u32::MAX);
        }
        SearchFields { text, ends }
    }

    /// The lowercased `field`.
    pub fn get(&self, field: Field) -> &str {
        let i = field as usize;
        let start = i.checked_sub(1).map_or(0, |prev| self.ends[prev] as usize);
        self.text.get(start..self.ends[i] as usize).unwrap_or("")
    }
}

/// No position: the set is not listed.
const HIDDEN: u32 = u32::MAX;

/// What a set is ordered by, worked out when the list is filtered.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct SortKey {
    group: u32,
    /// The lowest rating among the listed difficulties; infinite when none is rated.
    stars: f32,
}

/// The sets and difficulties of a [`SongList`] that pass the query and the filter row's rules,
/// as indices into it, in the order the rules give. The buffers are sized for the list when
/// the filter is made ([`SongFilter::for_list`]), off the update thread, so that filtering
/// never allocates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SongFilter {
    /// Indices of the visible sets, in display order.
    sets: Vec<usize>,
    /// Per set of the list, the range of `difficulties` it lists (empty for hidden sets).
    bounds: Vec<(u32, u32)>,
    /// Per set of the list, its position among the visible sets or [`HIDDEN`].
    slots: Vec<u32>,
    /// Per set of the list, what it is ordered by.
    keys: Vec<SortKey>,
    /// Indices of the visible difficulties, ascending within a set.
    difficulties: Vec<usize>,
}

/// Compares two texts ignoring case, per character, without allocating.
fn cmp_text(a: &str, b: &str) -> std::cmp::Ordering {
    a.chars()
        .flat_map(char::to_lowercase)
        .cmp(b.chars().flat_map(char::to_lowercase))
}

/// The group of a set under `mode`.
fn group_of(mode: GroupMode, artist: &str, stars: f32) -> u32 {
    match mode {
        GroupMode::None => 0,
        GroupMode::Artist => match artist.chars().next().map(|c| c.to_ascii_lowercase()) {
            Some(c @ '0'..='9') => c as u32 - '0' as u32,
            Some(c @ 'a'..='z') => 10 + (c as u32 - 'a' as u32),
            _ => 40,
        },
        GroupMode::Stars => {
            if stars.is_finite() {
                stars.max(0.0).floor() as u32
            } else {
                u32::MAX
            }
        }
    }
}

impl SongFilter {
    /// A filter with room for every set and difficulty of `list`, showing all of them.
    pub fn for_list(list: &SongList) -> SongFilter {
        let sets = list.sets.len();
        let mut filter = SongFilter {
            sets: Vec::with_capacity(sets),
            bounds: Vec::with_capacity(sets),
            slots: Vec::with_capacity(sets),
            keys: Vec::with_capacity(sets),
            difficulties: Vec::with_capacity(list.sets.iter().map(|s| s.difficulties.len()).sum()),
        };
        filter.apply(list, &SearchQuery::default());
        filter
    }

    /// The buffers' capacities, to check that filtering stays within them.
    #[cfg(test)]
    pub(super) fn capacities(&self) -> [usize; 5] {
        [
            self.sets.capacity(),
            self.bounds.capacity(),
            self.slots.capacity(),
            self.keys.capacity(),
            self.difficulties.capacity(),
        ]
    }

    /// Number of visible sets.
    pub fn set_count(&self) -> usize {
        self.sets.len()
    }

    /// Index into the list of the visible set at `position`.
    pub fn set_index(&self, position: usize) -> Option<usize> {
        self.sets.get(position).copied()
    }

    /// Position among the visible sets of the set at `index` in the list.
    pub fn set_position(&self, index: usize) -> Option<usize> {
        self.slots
            .get(index)
            .copied()
            .filter(|&slot| slot != HIDDEN)
            .map(|slot| slot as usize)
    }

    fn range(&self, set: usize) -> std::ops::Range<usize> {
        self.sets
            .get(set)
            .and_then(|&index| self.bounds.get(index))
            .map_or(0..0, |&(start, end)| start as usize..end as usize)
    }

    /// Number of visible difficulties of the visible set at `set`.
    pub fn difficulty_count(&self, set: usize) -> usize {
        self.range(set).len()
    }

    /// Index into the set of the visible difficulty at `position` of the visible set `set`;
    /// `position` itself when there is none (a set without difficulties).
    pub fn difficulty_index(&self, set: usize, position: usize) -> usize {
        let range = self.range(set);
        self.difficulties
            .get(range.start + position)
            .filter(|_| range.start + position < range.end)
            .copied()
            .unwrap_or(position)
    }

    /// Position among the visible difficulties of the visible set `set` of the difficulty at
    /// `index` in the list's set.
    pub fn difficulty_position(&self, set: usize, index: usize) -> Option<usize> {
        let range = self.range(set);
        self.difficulties[range].binary_search(&index).ok()
    }

    /// Number of rows when the visible set at `selected_set` is expanded.
    pub fn row_count(&self, selected_set: usize) -> usize {
        self.sets.len() + self.difficulty_count(selected_set)
    }

    /// The row at flat index `index` when the visible set at `selected_set` is expanded,
    /// with indices into the list.
    pub fn row(&self, selected_set: usize, index: usize) -> Option<Row> {
        let below = self.difficulty_count(selected_set);
        let set_row = |position: usize| self.sets.get(position).map(|&set| Row::Set(set));
        if index <= selected_set {
            set_row(index)
        } else if index <= selected_set + below {
            Some(Row::Difficulty {
                set: *self.sets.get(selected_set)?,
                difficulty: self.difficulty_index(selected_set, index - selected_set - 1),
            })
        } else {
            set_row(index - below)
        }
    }

    /// Recomputes the visible sets of `list` for `query`, with no star range, collection or
    /// grouping, in the library's order. Does not allocate while the buffers have the
    /// capacity [`SongFilter::for_list`] gave them.
    pub fn apply(&mut self, list: &SongList, query: &SearchQuery) {
        self.apply_with(list, query, &FilterRules::default());
    }

    /// Recomputes the visible sets of `list`: the difficulties that pass `query` (ADR-0099)
    /// and `rules` (the star range and the collection), ordered by `rules`. A set is listed
    /// when one of its difficulties passes. Does not allocate while the buffers have the
    /// capacity [`SongFilter::for_list`] gave them.
    pub fn apply_with(&mut self, list: &SongList, query: &SearchQuery, rules: &FilterRules<'_>) {
        let count = list.sets.len();
        self.sets.clear();
        self.difficulties.clear();
        self.bounds.clear();
        self.bounds.resize(count, (0, 0));
        self.slots.clear();
        self.slots.resize(count, HIDDEN);
        self.keys.clear();
        self.keys.resize(count, SortKey::default());

        // A blank query with nothing narrowed shows everything, sets without difficulties
        // too.
        let blank = query.as_str().trim().is_empty();
        let filtering = !blank || rules.narrows();
        let criteria = Criteria::parse(query.as_str());
        for (index, set) in list.sets.iter().enumerate() {
            let first = self.difficulties.len();
            let mut lowest = f32::INFINITY;
            for (d, difficulty) in set.difficulties.iter().enumerate() {
                if (blank || criteria.matches(difficulty))
                    && rules.passes(difficulty.stars, difficulty.key)
                {
                    self.difficulties.push(d);
                    if let Some(stars) = difficulty.stars {
                        lowest = lowest.min(stars);
                    }
                }
            }
            if filtering && self.difficulties.len() == first {
                continue;
            }
            self.bounds[index] = (first as u32, self.difficulties.len() as u32);
            self.keys[index] = SortKey {
                group: group_of(rules.group, set.sort_artist(), lowest),
                stars: lowest,
            };
            self.sets.push(index);
        }

        let keys = &self.keys;
        let sort = rules.sort;
        self.sets.sort_unstable_by(|&a, &b| {
            let (ka, kb) = (&keys[a], &keys[b]);
            let (sa, sb) = (&list.sets[a], &list.sets[b]);
            let by_name = || {
                cmp_text(sa.sort_artist(), sb.sort_artist())
                    .then_with(|| cmp_text(sa.sort_title(), sb.sort_title()))
            };
            ka.group
                .cmp(&kb.group)
                .then_with(|| match sort {
                    // The library lists the sets by artist and title already: that order
                    // is kept (ties fall to the list index).
                    SortMode::Artist => std::cmp::Ordering::Equal,
                    SortMode::Title => cmp_text(sa.sort_title(), sb.sort_title())
                        .then_with(|| cmp_text(sa.sort_artist(), sb.sort_artist())),
                    SortMode::Mapper => cmp_text(&sa.creator, &sb.creator).then_with(by_name),
                    SortMode::Stars => ka.stars.total_cmp(&kb.stars).then_with(by_name),
                })
                .then(a.cmp(&b))
        });
        for (position, &index) in self.sets.iter().enumerate() {
            self.slots[index] = position as u32;
        }
    }
}
