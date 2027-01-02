//! The search and the pages inside the panel: which rows show.

use super::*;

impl SettingsScreen {
    /// Gives the search the text it looks in for each row, lowercased (a row without one
    /// never matches). The application makes it off the hot paths, in the language shown.
    pub fn set_search_texts(&mut self, texts: Arc<[Box<str>]>) {
        self.texts = texts;
        self.refilter();
    }

    /// What the player typed.
    pub fn search(&self) -> &SearchQuery {
        &self.search
    }

    /// Whether the rows shown are the search's results.
    pub fn searching(&self) -> bool {
        !self.search.is_empty()
    }

    /// Whether row `row` takes room: not hidden, and matching the search if there is one.
    pub(super) fn visible(&self, row: usize) -> bool {
        if row >= self.len || self.hidden[row] {
            return false;
        }
        // The page shows its own rows; the list shows them only as search results.
        let on_page = self.is_page_row(row);
        let place = if self.page {
            usize::from(self.section_of[row]) == usize::from(self.page_at)
        } else {
            !on_page || self.searching()
        };
        // The settings of a closed filter are not shown (but a search finds them).
        let folded = !self.searching() && self.parent_filter[row] != u16::MAX && {
            !matches!(
                self.widgets[usize::from(self.parent_filter[row])],
                RowWidget::Filter(f) if f.expanded || f.closing != 0
            )
        };
        place && !folded && (!self.searching() || self.matched[row]) && self.guest_shows(row)
    }

    /// Whether row `row` is a guest.
    pub(super) fn is_guest(&self, row: usize) -> bool {
        let (first, count) = self.guests;
        row >= usize::from(first) && row < usize::from(first) + usize::from(count)
    }

    /// `layout` as row `row` stands in it.
    pub(super) fn layout_of(&self, row: usize, layout: &SettingsLayout) -> SettingsLayout {
        if self.is_guest(row) {
            layout.nested()
        } else {
            *layout
        }
    }

    /// A guest shows under a header that is shown, never in a search; other rows pass.
    fn guest_shows(&self, row: usize) -> bool {
        if !self.is_guest(row) {
            return true;
        }
        let owner = usize::from(self.parent_filter[row]);
        !self.searching() && owner < self.len && !self.hidden[owner]
    }

    /// The sound header the guests are under: the open one, else the closing one.
    fn guest_owner(&self) -> Option<usize> {
        let head = |open: bool| {
            (0..self.len).find(|row| {
                matches!(self.widgets[*row], RowWidget::Filter(f)
                    if f.play && (f.expanded || (!open && f.closing != 0)))
            })
        };
        head(true).or_else(|| head(false))
    }

    /// Gives the guests their header and puts them after it in the visual order.
    pub(super) fn place_guests(&mut self) {
        let owner = self.guest_owner();
        let (first, count) = self.guests;
        let guests = usize::from(first)..usize::from(first) + usize::from(count);
        for row in guests.clone() {
            self.parent_filter[row] = owner.map_or(u16::MAX, |o| o as u16);
        }
        let mut n = 0;
        let order = &mut self.order;
        let mut put = |row: usize| {
            order[n] = row as u16;
            n += 1;
        };
        for row in self.base[..self.len]
            .iter()
            .map(|row| usize::from(*row))
            .filter(|row| !guests.contains(row))
        {
            put(row);
            if owner == Some(row) {
                guests.clone().for_each(&mut put);
            }
        }
        if owner.is_none() {
            guests.for_each(put);
        }
    }

    /// Makes the rows `first..first + count` guests: the one set of settings that stands
    /// under the open [`RowKind::Sound`] header, inside its card, whatever group that header
    /// is in. They are of the headers' page section, given after all headers, in a group of
    /// their own. With no header open they are hidden. Does not allocate.
    pub fn set_guests(&mut self, first: usize, count: usize) {
        let first = first.min(self.len);
        let count = count.min(self.len - first);
        self.guests = (first as u16, count as u16);
        self.recompute_slots();
        if !self.shown(self.focus) {
            self.focus = self.first_shown().unwrap_or(0);
        }
    }

    /// The header of the open sound.
    pub fn open_sound(&self) -> Option<usize> {
        (0..self.len)
            .find(|row| matches!(self.widgets[*row], RowWidget::Filter(f) if f.play && f.expanded))
    }

    /// Whether row `row` belongs to the key bindings page.
    pub(super) fn is_page_row(&self, row: usize) -> bool {
        is_page_section(usize::from(self.section_of[row]))
    }

    /// The group row `row` is shown in: a page row takes the nav row's in the list's search.
    pub(super) fn group_of(&self, row: usize) -> u16 {
        if self.is_page_row(row) && !self.page {
            self.parents[page_index(usize::from(self.section_of[row]))].1
        } else if self.is_guest(row) && usize::from(self.parent_filter[row]) < self.len {
            // A guest is in its header's card.
            self.groups[usize::from(self.parent_filter[row])]
        } else {
            self.groups[row]
        }
    }

    /// Whether row `row` is among the rows shown: all sections are one list.
    pub(super) fn shown(&self, row: usize) -> bool {
        self.visible(row)
    }

    // Ported from osu-framework 2026.921.1: osu.Framework/Graphics/Containers/SearchContainer.cs (match)
    /// Matches the rows against the search: every word a substring of the row's text. Notes
    /// never match. Renumbers the rows, and puts the focus on the first result and the
    /// scroll target on it (the search cleared, back where the list was before the search,
    /// with the focus on the first row there). Does not allocate.
    pub(super) fn refilter(&mut self) {
        self.compute_matches();
        self.close_dropdowns();
        self.recompute_slots();
        self.pinned = None;
        // The results are the whole list: its first line is a header over the first match.
        self.scroll = if self.searching() {
            0.0
        } else {
            self.before_search
        };
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
        let first = if self.searching() {
            self.first_shown()
        } else {
            self.first_at(self.scroll)
        };
        if let Some(row) = first {
            self.focus = row;
        }
    }

    /// Which rows match the search. On the key bindings page the names of a row's key count
    /// as well, and the two plates of a line match together.
    pub(super) fn compute_matches(&mut self) {
        let texts = Arc::clone(&self.texts);
        let keys = Arc::clone(&self.key_texts);
        let page = self.page;
        // Every word, as typed or as read on the other keyboard layout (ADR-0137).
        with_term_pairs(&self.search, |terms| {
            let hit = |text: &str| {
                terms
                    .iter()
                    .all(|&(term, alt)| text.contains(term) || text.contains(alt))
            };
            for row in 0..self.len {
                self.matched[row] = !is_inert(&self.widgets[row])
                    && (texts.get(row).is_some_and(|text| hit(text))
                        || (page && keys.get(row).is_some_and(|text| hit(text))));
            }
        });
        if page {
            for row in 1..self.len {
                if matches!(&self.widgets[row], RowWidget::Key(k) if k.compact && k.alt) {
                    let either = self.matched[row] || self.matched[row - 1];
                    self.matched[row] = either;
                    self.matched[row - 1] = either;
                }
            }
        }
    }

    /// Opens the key bindings page over the list: the page starts at its top with an empty
    /// search, on the focused row when that is one of its rows (a result of the list's
    /// search), else on its first. The list's place, search and focus are kept for
    /// [`Self::close_page`]. Does not allocate.
    pub fn open_page(&mut self) {
        self.open_page_at(PAGE_SECTION);
    }

    /// [`Self::open_page`] for the page of `section` ([`PAGE_SECTION`] or [`TABLET_SECTION`]).
    pub fn open_page_at(&mut self, section: usize) {
        if self.page || !is_page_section(section) {
            return;
        }
        self.page_at = section as u8;
        let focus = self.focus;
        let on_page = self.is_page_row(focus);
        self.saved = SavedList {
            search: self.search,
            scroll: self.scroll,
            shown: self.shown,
            before_search: self.before_search,
            pinned: self.pinned,
            focus,
        };
        self.close_dropdowns();
        self.page = true;
        self.set_search(SearchQuery::default());
        self.before_search = 0.0;
        self.refilter();
        self.scroll = 0.0;
        self.shown = 0.0;
        self.pinned = None;
        if on_page && self.shown(focus) {
            self.focus = focus;
            self.scroll_to_focus();
            self.shown = self.scroll;
        }
        self.keyboard_focus = true;
        self.sync_key_hints();
    }

    /// Closes the key bindings page: the list is as it was, in place and search, with the
    /// focus where it was (on the nav row, or on the result that opened the page). A
    /// listening row stops. Does not allocate.
    pub fn close_page(&mut self) {
        if !self.page {
            return;
        }
        for row in 0..self.len {
            if let RowWidget::Key(k) = &mut self.widgets[row] {
                k.bind.input::<KeyValue>(
                    KeyBindInput::Back,
                    &KeyBindLayout::new(Rect::default(), 1.0),
                );
            }
        }
        self.page = false;
        let saved = std::mem::take(&mut self.saved);
        self.set_search(saved.search);
        self.compute_matches();
        self.recompute_slots();
        self.before_search = saved.before_search;
        self.scroll = saved.scroll.clamp(0.0, self.max_scroll());
        self.shown = saved.shown.clamp(0.0, self.max_scroll());
        self.pinned = saved
            .pinned
            .filter(|section| self.header(*section).is_some());
        self.focus = if self.shown(saved.focus) {
            saved.focus
        } else {
            self.first_at(self.scroll).unwrap_or(0)
        };
        self.keyboard_focus = true;
        self.sync_key_hints();
    }

    /// Whether a page (key bindings or tablet) is open.
    pub fn page_open(&self) -> bool {
        self.page
    }

    /// The section of the open page's rows.
    pub fn page_section(&self) -> Option<usize> {
        self.page.then_some(usize::from(self.page_at))
    }

    pub(super) fn type_char(&mut self, c: char) {
        if c.is_control() || (c.is_whitespace() && self.search.is_empty()) {
            return;
        }
        self.search_focus = true;
        let mut utf8 = [0u8; 4];
        self.search_insert(c.encode_utf8(&mut utf8));
    }

    pub(super) fn erase(&mut self) {
        self.search_focus = true;
        if self.search_sel.erase(&mut self.search, true, false) {
            self.refilter();
        }
    }

    pub(super) fn erase_word(&mut self) {
        self.search_focus = true;
        if self.search_sel.erase(&mut self.search, true, true) {
            self.refilter();
        }
    }

    /// Clears the search; returns whether there was one.
    pub(super) fn clear_search(&mut self) -> bool {
        if self.search.is_empty() {
            return false;
        }
        self.search.clear();
        self.search_sel = Selection::default();
        self.search_scroll = 0.0;
        self.refilter();
        true
    }

    /// The rows shown that can take the focus: not notes.
    pub(super) fn shown_rows(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.len).filter(|row| self.shown(*row) && !is_inert(&self.widgets[*row]))
    }

    /// The first row of the list that can take the focus.
    pub(super) fn first_shown(&self) -> Option<usize> {
        self.shown_rows().min_by_key(|row| self.slot(*row))
    }
}
