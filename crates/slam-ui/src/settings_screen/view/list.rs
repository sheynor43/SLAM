//! Drawing the panel: the rows with their controls, the folds between them and what opens
//! over them.

use super::*;

/// How [`SettingsView::push`] splits what it wrote, for the layers the application draws
/// (ADR-0211): `[0, list)` is the panel itself, `[list, over)` the list's rows and cards, to be
/// drawn clipped to `clip`, `[over, end)` what lies over the list. Each is a point in
/// `(shapes, text)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelLayers {
    /// Where the clipped list starts.
    pub list: (u32, u32),
    /// Where the layer over the list starts.
    pub over: (u32, u32),
    /// The list's viewport, pixels: the content area, below the pinned head.
    pub clip: Rect,
}

/// What [`SettingsView::push_list`] leaves for the layer over the rows.
pub(super) struct ListLayers {
    pub(super) open_row: Option<usize>,
    help_tip: Option<(usize, Rect, f32)>,
}

/// How the band under the focused row is drawn in a frame.
#[derive(Clone, Copy)]
pub(super) struct RowBand {
    /// The focused row has a band now.
    pub(super) show: bool,
    pub(super) keys: f32,
    pub(super) fade: f32,
}

impl SettingsView {
    /// Draws row `row`'s name in `rect`, `pad` from its left edge.
    #[allow(clippy::too_many_arguments)]
    pub fn push_label(
        &self,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        row: usize,
        rect: &Rect,
        pad: f32,
        colour: Color,
        theme: &Theme,
    ) {
        if let Some(line) = self.labels.get(row) {
            push_left(text, line, rect, pad, colour, glyphs, theme);
        }
    }

    /// Where the help mark of row `row` (at `slot`, grown by `grow`) is under `layout`, for the
    /// screenshots; `None` for a row without one.
    pub fn help_mark(
        &self,
        layout: &SettingsLayout,
        row: usize,
        slot: usize,
        grow: Grow,
    ) -> Option<Rect> {
        self.row_boxes(layout, row, slot, false, false, grow).help
    }

    /// Draws app-owned artwork in the clipped list, including its outgoing page.
    #[allow(clippy::too_many_arguments)]
    pub fn push_with_strip(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        width: f32,
        height: f32,
        snapshot: &SettingsSnapshot,
        pose: Pose,
        white: AtlasRegion,
        now_ns: u64,
        artwork: &mut dyn FnMut(&mut ShapeBatch, &StripPlacement),
    ) -> PanelLayers {
        self.strip = None;
        let frame = Frame { width, height };
        if frame != self.frame {
            self.frame = frame;
            self.lay_out();
        }
        // The list rises into place when the panel opens: it was not drawn just before.
        let mut opened = false;
        if self
            .last_push_ns
            .is_none_or(|last| now_ns.saturating_sub(last) > WAVE_GAP_NS)
        {
            self.wave_start_ns = now_ns;
            self.last_page = snapshot.page;
            opened = true;
        }
        self.last_push_ns = Some(now_ns);
        // The key bindings page slides over the list, and back: the list as it was the frame
        // before fades out where it stands.
        if snapshot.page != self.last_page {
            self.last_page = snapshot.page;
            if let Some(ghost) = &mut self.ghost {
                ghost.clone_from(&self.prev);
            }
            // With the animations off the page is simply there.
            self.page_move = (self.theme.animations != Animations::Off)
                .then_some((now_ns, if snapshot.page { 1.0 } else { -1.0 }));
        }
        (*self.prev).clone_from(snapshot);
        if self.dynamic_seen != snapshot.dynamic_generation {
            self.dynamic_seen = snapshot.dynamic_generation;
            self.refresh_dynamic(&snapshot.dynamic_labels);
        }
        if let Some(value) = &mut self.value
            && value.seen != *snapshot.value_text
        {
            value.seen.clear();
            value.seen.push_str(&snapshot.value_text);
            let text = if value.seen.is_empty() {
                &value.fallback
            } else {
                &value.seen
            };
            if let Some(RowView::Action(button)) = self.views.get_mut(value.row) {
                button.set_label(text);
            }
        }
        if !Arc::ptr_eq(&self.conflicts_seen, &snapshot.key_conflicts) {
            self.conflicts_seen = Arc::clone(&snapshot.key_conflicts);
            self.refresh_conflicts();
        }
        self.note_results(snapshot, now_ns, opened);
        if self.marks_seen != snapshot.search {
            self.marks_seen = snapshot.search;
            self.compute_marks(&snapshot.search);
        }
        if snapshot.searching && self.counter_seen != snapshot.results {
            self.counter_seen = snapshot.results;
            if let Some(text) = self
                .results_texts
                .get(usize::from(snapshot.results))
                .or(self.results_texts.last())
            {
                self.counter.text.clear();
                self.counter.text.push_str(text);
                self.type_setter
                    .lay_out_face(&mut self.counter, self.theme.note_face(self.layout.scale));
            }
        }
        if self.search_seen != snapshot.search {
            self.search_seen = snapshot.search;
            self.search_type.observe(snapshot.search.as_str(), now_ns);
        }
        let search_size = if self.theme.ui_stable {
            self.theme.settings_stable.search_size * self.layout.stable_unit()
        } else {
            self.theme.settings_search_size * self.layout.scale
        };
        let search_face = Face {
            size: search_size,
            weight: self.type_setter.weight(),
            width: slam_text::NORMAL_WIDTH,
        };
        self.search
            .sync(&mut self.type_setter, search_face, snapshot.search.as_str());
        let mut layout = self
            .layout
            .shifted(pose.offset * width)
            .scrolled(snapshot.scroll);
        let (theme, opacity) = (self.theme, pose.opacity);
        if theme.ui_stable {
            return self.push_stable(
                shapes, text, glyphs, width, height, snapshot, &layout, opacity, white, now_ns,
                artwork,
            );
        }
        // As the panel comes in its head and the section icons trail it, one after another.
        if self.wave_on && theme.settings_trail > 0.0 {
            let trail = |n: usize| {
                let start =
                    self.wave_start_ns + n as u64 * Theme::ns(theme.settings_trail_stagger_ms);
                let t = progress(start, now_ns, Theme::ns(theme.settings_panel_ms));
                (1.0 - ease_swift(t)) * theme.settings_trail * layout.scale
            };
            let head = [trail(1), trail(3), trail(5)];
            for (n, tab) in layout.tabs.iter_mut().enumerate() {
                tab.x -= trail(n);
            }
            layout.title.x -= head[0];
            layout.subtitle.x -= head[1];
            layout.search_box.x -= head[2];
        }
        let scale = layout.scale;
        let pad = theme.widget_pad * scale;

        // The strip of section icons, under the tabs.
        draw(
            shapes,
            white,
            &layout.strip,
            faded(theme.bg[0], opacity * STRIP_OPACITY),
            Look::Plain,
            &theme,
            scale,
        );
        // The pinned head: title, subtitle and the search box; on the key bindings page the
        // back button, the page's title and the path to it.
        let page = snapshot.page;
        // The head's texts follow the page (the title, its path, the search's hint); while a
        // page comes or goes the old ones fade out and slide away as the new ones come in.
        let lines_of = |page: bool, section: usize| -> [&Line; 3] {
            if page {
                let [title, subtitle, placeholder] =
                    &self.keys.pages[crate::settings_screen::page_index(section)];
                [title, subtitle, placeholder]
            } else {
                [&self.title, &self.subtitle, &self.placeholder]
            }
        };
        let new_lines = lines_of(page, snapshot.page_section);
        let old_lines = self
            .ghost
            .as_ref()
            .map(|g| lines_of(g.page, g.page_section));
        // How far the change is (0 to 1) and which way it goes.
        let head_move = self.page_move.map(|(start, direction)| {
            let t = progress(start, now_ns, Theme::ns(theme.settings_page_ms));
            (ease_out_cubic(t), direction)
        });
        let head_slide = 10.0 * scale;
        // Draws the texts `which` (0 title, 1 path, 2 the search's hint) of both sets.
        let push_head = |text: &mut SpriteBatch,
                         glyphs: &mut GlyphCache,
                         which: usize,
                         rect: &Rect,
                         dx: f32,
                         colour: Color| {
            let sets: [(Option<[&Line; 3]>, f32, f32); 2] = match head_move {
                Some((t, direction)) => [
                    (Some(new_lines), t, direction * (1.0 - t) * head_slide),
                    (old_lines, 1.0 - t, -direction * t * head_slide),
                ],
                None => [(Some(new_lines), 1.0, 0.0), (None, 0.0, 0.0)],
            };
            for (set, alpha, slide) in sets {
                let Some(set) = set else {
                    continue;
                };
                if alpha <= 0.0 {
                    continue;
                }
                let first = text.len();
                push_left(
                    text,
                    set[which],
                    rect,
                    dx,
                    faded(colour, opacity * alpha),
                    glyphs,
                    &theme,
                );
                if slide != 0.0 {
                    let by = Affine::about([0.0; 2], 1.0, 0.0, [slide, 0.0]);
                    text.transform_from(first, &by, [1.0; 4]);
                }
            }
        };
        let shift = if page {
            let back = layout.back_button();
            let hover = back.contains(snapshot.pointer[0], snapshot.pointer[1]);
            let look = Look::Round;
            let fill = if hover {
                theme.button_hover_fill
            } else {
                theme.button_fill
            };
            draw(
                shapes,
                white,
                &back,
                faded(fill, opacity),
                look,
                &theme,
                scale,
            );
            icons::push_icon(
                text,
                glyphs,
                &back,
                0.5,
                faded(theme.text, opacity),
                icons::Icon::ChevronLeft,
                &theme,
            );
            back.width + pad
        } else {
            0.0
        };
        let shifted = |rect: Rect| Rect {
            x: rect.x + shift,
            width: (rect.width - shift).max(0.0),
            ..rect
        };
        push_head(text, glyphs, 0, &shifted(layout.title), 0.0, theme.text);
        push_head(
            text,
            glyphs,
            1,
            &shifted(layout.subtitle),
            0.0,
            theme.disabled_text,
        );
        let search = layout.search();
        let field = faded(theme.button_fill, opacity);
        draw(
            shapes,
            white,
            &search,
            field,
            Look::Radius(SETTINGS_TILE_RADIUS),
            &theme,
            layout.scale,
        );
        // The magnifier at the field's left; the text starts after it.
        let em = search.height * SEARCH_ICON;
        // The drawing starts a seventh of the em in; its left edge sits one pad from the box.
        let glass = Rect {
            x: search.x + pad - em * 0.117 - (search.height - em) / 2.0,
            width: search.height,
            ..search
        };
        icons::push_icon(
            text,
            glyphs,
            &glass,
            SEARCH_ICON,
            faded(theme.disabled_text, opacity),
            icons::Icon::Search,
            &theme,
        );
        let text_pad = pad + em * SEARCH_ICON_INK + SEARCH_GAP * scale;
        if snapshot.search.is_empty() {
            push_head(text, glyphs, 2, &search, text_pad, theme.disabled_text);
        }
        // The text shows through a window that stops before the counter and the clear
        // button; it scrolls to the caret, and a selection is a band behind it. The newest
        // character slides in while the text fits (ADR-0167).
        let window = layout.search_text();
        let type_pose = self.search_type.pose(now_ns, &theme, layout.scale);
        let fits = self.search.stops().width() <= window.width;
        let caret_alpha = self
            .search_type
            .caret_alpha(now_ns, &theme, !snapshot.search.is_empty());
        let line_y = search.y + (search.height - self.search.line.layout.height()) / 2.0;
        if fits && !snapshot.search.is_empty() && type_pose != crate::typing::TypePose::SETTLED {
            // The selection band and the caret, then the text with its pose.
            self.search.push(
                shapes,
                text,
                glyphs,
                white,
                &theme,
                &window,
                line_y,
                snapshot.search_scroll,
                &snapshot.search_sel,
                Color::TRANSPARENT,
                Some(caret_alpha),
                opacity,
                layout.scale,
            );
            let line = &self.search.line;
            crate::text::push_text_styled(
                text,
                &line.layout,
                [window.x - snapshot.search_scroll, line_y],
                faded(theme.text, opacity),
                glyphs,
                &theme,
                crate::typing::styler(&line.layout, faded(theme.text, opacity), type_pose),
            );
        } else {
            self.search.push(
                shapes,
                text,
                glyphs,
                white,
                &theme,
                &window,
                line_y,
                snapshot.search_scroll,
                &snapshot.search_sel,
                faded(theme.text, opacity),
                Some(caret_alpha),
                opacity,
                layout.scale,
            );
        }
        let pointer = snapshot.pointer;
        if snapshot.searching {
            // The field takes an accent outline while a query is typed; the counter and the
            // clear button sit at its right end.
            let outline = theme.focus_ring_width * scale;
            shapes.push_shape(&slam_render::shape::Shape {
                radius: SETTINGS_TILE_RADIUS * scale,
                outline,
                ..slam_render::shape::Shape::new(
                    white.texture,
                    white.uv,
                    [search.x, search.y],
                    [search.width, search.height],
                    faded(theme.accent, opacity),
                )
            });
            let clear = layout.search_clear();
            let hover = clear.contains(pointer[0], pointer[1]);
            let ink = if hover {
                theme.text
            } else {
                theme.disabled_text
            };
            push_left(
                text,
                &self.clear_mark,
                &Rect {
                    x: clear.x + (clear.width - self.clear_mark.layout.width()) / 2.0 - pad,
                    ..clear
                },
                pad,
                faded(ink, opacity),
                glyphs,
                &theme,
            );
            let counter = Rect {
                x: clear.x - self.counter.layout.width() - pad,
                width: self.counter.layout.width(),
                ..search
            };
            push_left(
                text,
                &self.counter,
                &counter,
                0.0,
                faded(theme.disabled_text, opacity),
                glyphs,
                &theme,
            );
            // (The key hints that stood under the search box are gone: they lay over the
            // results.)
        }
        let mut hovered = None;
        let mut marker = None;
        let fade = (theme.settings_tab_fade_ms.max(0.0) * 1.0e6) as u64;
        for i in 0..self.tabs.len().min(MAX_SECTIONS) {
            // The icon alone, brightening when pointed at, a plate and a thin accent bar at
            // the strip's edge for the section at the top (ADR-0173, ADR-0210).
            let rect = layout.tabs[i];
            let hover = rect.contains(pointer[0], pointer[1]);
            if hover {
                hovered = Some(i);
            }
            let current = i == snapshot.section;
            let (lit, bar) = (
                f32::from(u8::from(hover || current)),
                f32::from(u8::from(current)),
            );
            if !self.tabs_ready {
                self.tab_lit[i] = Towards::rest(lit, now_ns);
                self.tab_bar[i] = Towards::rest(bar, now_ns);
            }
            self.tab_lit[i].aim(lit, now_ns, fade, ease_out_cubic);
            self.tab_bar[i].aim(bar, now_ns, fade, ease_out_cubic);
            let lit = self.tab_lit[i].at(now_ns, fade, ease_out_cubic);
            let bar = self.tab_bar[i].at(now_ns, fade, ease_out_cubic);
            if bar > 0.0 {
                draw(
                    shapes,
                    white,
                    &rect,
                    faded(theme.bg[3], opacity * bar),
                    Look::Round,
                    &theme,
                    scale,
                );
            }
            if current {
                // Where the accent marker goes, in the strip's own space.
                marker = Some(Rect {
                    x: 0.0,
                    y: rect.y + rect.height * 0.2,
                    width: theme.settings_tab_bar_width * scale,
                    height: rect.height * 0.6,
                });
            }
            let mut alpha =
                theme.settings_tab_idle_alpha + (1.0 - theme.settings_tab_idle_alpha) * lit;
            let count = snapshot.section_counts[i];
            if snapshot.searching && count == 0 {
                // No results here: dimmed, and a click does nothing.
                alpha *= EMPTY_TAB_ALPHA;
            }
            icons::push_icon(
                text,
                glyphs,
                &rect,
                theme.settings_tab_icon_share,
                faded(theme.text, opacity * alpha),
                icons::icon(i),
                &theme,
            );
            // The number of results of the section, on a small plate at the icon's corner:
            // it pops in, bumps when the number changes and fades out with the search.
            let wanted = f32::from(u8::from(snapshot.searching && count > 0));
            let pop_ns = Theme::ns(theme.settings_badge_ms);
            if !self.tabs_ready {
                self.badge_show[i] = Towards::rest(wanted, now_ns);
            }
            if wanted > 0.0 {
                if self.badge_count[i] != count && self.badge_count[i] != 0 && self.tabs_ready {
                    self.badge_bump_ns[i] = now_ns;
                }
                self.badge_count[i] = count;
            }
            self.badge_show[i].aim(wanted, now_ns, pop_ns, linear);
            let shown = self.badge_show[i].at(now_ns, pop_ns, linear);
            if shown > 0.0 && self.badge_count[i] > 0 {
                let line = &self.count_lines[usize::from(self.badge_count[i]).min(MAX_COUNT) - 1];
                let height = line.layout.height();
                let width = (line.layout.width() + 0.6 * height).max(height);
                let plate = Rect {
                    x: rect.x + rect.width - width * 0.8,
                    y: rect.y + rect.height * 0.08,
                    width,
                    height,
                };
                let bump = progress(self.badge_bump_ns[i], now_ns, pop_ns);
                let bumped = if self.badge_bump_ns[i] == u64::MAX || bump >= 1.0 {
                    1.0
                } else {
                    1.0 + theme.settings_badge_bump * (bump * std::f32::consts::PI).sin()
                };
                let from = theme.settings_badge_from;
                let size = (from + (1.0 - from) * ease_out_back(shown)) * bumped;
                let alpha = ease_out_cubic(shown);
                let first = (shapes.len(), text.len());
                draw(
                    shapes,
                    white,
                    &plate,
                    faded(theme.highlight, opacity * alpha),
                    Look::Pill,
                    &theme,
                    scale,
                );
                push_left(
                    text,
                    line,
                    &plate,
                    (width - line.layout.width()) / 2.0,
                    faded(theme.bg[0], opacity * alpha),
                    glyphs,
                    &theme,
                );
                if (size - 1.0).abs() > 1e-4 {
                    let map = Affine::about(plate.centre(), size, 0.0, [0.0; 2]);
                    shapes.transform_from(first.0, &map, [1.0; 4]);
                    text.transform_from(first.1, &map, [1.0; 4]);
                }
            }
        }
        self.tabs_ready = true;
        if let Some(target) = marker {
            // The marker slides from icon to icon (the tab fade's time); the first one stands.
            let at = self
                .tab_marker
                .follow(target, now_ns, Theme::ns(theme.settings_tab_fade_ms));
            let mark = Rect {
                x: layout.strip.x,
                ..at
            };
            draw(
                shapes,
                white,
                &mark,
                faded(theme.accent, opacity),
                Look::Pill,
                &theme,
                scale,
            );
        }
        // The name of the hovered section, in a plate beside its tab, and the popup of a
        // help mark are drawn last: the caller draws the rest first, then the shapes and
        // texts from the returned split on, so they cover the list's texts.
        let tip = hovered.filter(|_| snapshot.conflict.is_none()).map(|i| {
            let tab = layout.tabs[i];
            (
                i,
                Rect {
                    x: tab.x + tab.width + pad,
                    y: tab.y,
                    width: self.tabs[i].layout.width() + 2.0 * pad,
                    height: tab.height,
                },
            )
        });

        if let Some(conflict) = snapshot.conflict {
            self.prepare_dialog_key(conflict.key);
            self.push_conflict(shapes, text, glyphs, &layout, &conflict, opacity, white);
            // The dialog has no list: both layers are empty and sit at the end.
            let end = (shapes.len() as u32, text.len() as u32);
            return PanelLayers {
                list: end,
                over: end,
                clip: Rect::default(),
            };
        }
        let list_from = (shapes.len() as u32, text.len() as u32);

        let screen = Rect {
            x: 0.0,
            y: 0.0,
            width,
            height,
        };
        let mut slide = 0.0;
        let mut fade_in = 1.0;
        if let Some((start, direction)) = self.page_move {
            let t = progress(start, now_ns, Theme::ns(theme.settings_page_ms));
            if t >= 1.0 {
                self.page_move = None;
            } else {
                // The list that was out slides away and fades; the new one comes from the other
                // side.
                let eased = ease_out_cubic(t);
                let distance = PAGE_SHIFT * layout.content().width;
                let (first_shape, first_text) = (shapes.len(), text.len());
                if let Some(ghost) = self.ghost.take() {
                    // The outgoing list stays where it was scrolled to, whatever the new one
                    // (the page, or the list again) starts at.
                    let held = layout.scrolled(ghost.scroll);
                    self.push_list(
                        shapes, text, glyphs, white, &held, &ghost, opacity, now_ns, true, &screen,
                        artwork,
                    );
                    self.ghost = Some(ghost);
                }
                let away = Affine::about([0.0; 2], 1.0, 0.0, [-direction * distance * eased, 0.0]);
                let fade = [1.0, 1.0, 1.0, 1.0 - eased];
                shapes.transform_from(first_shape, &away, fade);
                text.transform_from(first_text, &away, fade);
                slide = direction * distance * (1.0 - eased);
                fade_in = eased;
            }
        }
        let (first_shape, first_text) = (shapes.len(), text.len());
        let out = self.push_list(
            shapes, text, glyphs, white, &layout, snapshot, opacity, now_ns, false, &screen,
            artwork,
        );
        if fade_in < 1.0 {
            let coming = Affine::about([0.0; 2], 1.0, 0.0, [slide, 0.0]);
            shapes.transform_from(first_shape, &coming, [1.0, 1.0, 1.0, fade_in]);
            text.transform_from(first_text, &coming, [1.0, 1.0, 1.0, fade_in]);
        }
        // With a list open no help pops up: the list is what the pointer is on, and a help
        // mark under it would put its popup over the list.
        let open_row = out.open_row;
        let help_tip = out.help_tip.filter(|_| open_row.is_none());
        // What follows is drawn unclipped, over the list.
        let over = (shapes.len() as u32, text.len() as u32);
        let content = layout.content();
        let clip = Rect {
            // Include the reset pills in the right gutter. The width is measured on the
            // panel at rest so its right edge slides with the list.
            width: (layout.width() - self.layout.content().x).max(content.width),
            ..content
        };
        // Start the fade at the search field and continue it across the gutter into the list.
        let search_bottom = layout.search().y + layout.search().height;
        let scrolled = (snapshot.scroll / SHADOW_SCROLL_CELLS).clamp(0.0, 1.0);
        let open = (1.0 + pose.offset).clamp(0.0, 1.0);
        let alpha = (theme.shadow_alpha * theme.shadow).min(0.95) * scrolled * opacity * open;
        if theme.effects && alpha > 0.0 {
            let depth = (SHADOW_DEPTH_CELLS * layout.cell()).min(clip.height)
                + (clip.y - search_bottom).max(0.0);
            shapes.push_shape(&Shape {
                gradient: Some(Gradient::Vertical(faded(theme.bg[0], 0.0))),
                ..Shape::new(
                    white.texture,
                    white.uv,
                    [clip.x, search_bottom],
                    [clip.width, depth],
                    faded(theme.bg[0], alpha),
                )
            });
        }
        // The scrollbar over the rows, under an open list.
        let bar = Scrollbar::new(
            layout.scrollbar_track(),
            snapshot.scroll_lines,
            snapshot.scroll_view,
            theme.scrollbar_min_thumb * scale,
        );
        self.bar_look.push(
            shapes,
            white,
            &bar,
            snapshot.scroll,
            snapshot.pointer,
            snapshot.scrollbar_held,
            opacity,
            &theme,
            scale,
            now_ns,
        );
        if let Some(i) = open_row {
            self.push_open_list(
                shapes, text, glyphs, &layout, snapshot, i, opacity, white, now_ns,
            );
        }
        if let Some((i, rect)) = tip {
            draw(
                shapes,
                white,
                &rect,
                faded(theme.widget_popup_fill, opacity),
                Look::Round,
                &theme,
                scale,
            );
            push_left(
                text,
                &self.tabs[i],
                &rect,
                pad,
                faded(theme.text, opacity),
                glyphs,
                &theme,
            );
        }
        // The help popup fades and rises in, and fades out where it was (theme durations).
        let fade_ns = Theme::ns(theme.tooltip_fade_ms);
        if help_tip.is_some() {
            self.help_last = help_tip;
        }
        self.help_fade.aim(
            f32::from(u8::from(help_tip.is_some())),
            now_ns,
            fade_ns,
            ease_out_cubic,
        );
        let fade = self.help_fade.at(now_ns, fade_ns, ease_out_cubic);
        if fade > 0.0
            && let Some((i, mark, row_opacity)) = self.help_last
            && let Some(tip) = self.help[i].as_mut()
        {
            let size = tip.popup_size(scale);
            let mut at = TooltipLayout::new(mark.x, mark.y, size, &screen, &theme, scale);
            at.popup.y += (1.0 - fade) * 6.0 * scale;
            tip.push_popup(shapes, text, glyphs, &at, row_opacity * fade, white);
        }
        PanelLayers {
            list: list_from,
            over,
            clip,
        }
    }

    /// The open dropdown of row `i` with its list, in the layer over the rows.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_open_list(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        layout: &SettingsLayout,
        snapshot: &SettingsSnapshot,
        i: usize,
        opacity: f32,
        white: AtlasRegion,
        now_ns: u64,
    ) {
        let (RowView::Dropdown(view), RowWidget::Dropdown(dropdown)) =
            (&mut self.views[i], &snapshot.widgets[i])
        else {
            return;
        };
        let bounds = layout.dropdown_at_g(
            usize::from(snapshot.slots[i]),
            dropdown.count(),
            snapshot.grow[i],
        );
        view.set_theme(&self.theme);
        view.set_live(snapshot.live);
        if let Some((row, (labels, sources))) = &snapshot.picker_texts
            && *row == i
        {
            view.set_picker_texts(labels, sources);
        }
        view.set_picker_unit(layout.picker_unit());
        view.set_picker_frame(
            snapshot
                .picker
                .filter(|(row, _)| *row == i)
                .map(|(_, frame)| frame),
        );
        view.push(
            shapes, text, glyphs, dropdown, &bounds, opacity, white, now_ns,
        );
        // The skin preview's sprites are drawn later, over this layer: they give way.
        if let Some(strip) = &self.strip {
            let list = bounds.list();
            let r = strip.rect;
            if r.x < list.x + list.width
                && list.x < r.x + r.width
                && r.y < list.y + list.height
                && list.y < r.y + r.height
            {
                self.strip = None;
            }
        }
    }

    /// The list: section headers, cards and rows of `snapshot` as `layout` places them.
    /// `ghost`: the list that a page transition fades out, drawn as it was and without
    /// touching what the live list animates. Returns what is drawn over the rows' texts.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_list(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        white: AtlasRegion,
        layout: &SettingsLayout,
        snapshot: &SettingsSnapshot,
        opacity: f32,
        now_ns: u64,
        ghost: bool,
        screen: &Rect,
        artwork: &mut dyn FnMut(&mut ShapeBatch, &StripPlacement),
    ) -> ListLayers {
        let content = layout.content();
        let theme = self.theme;
        let scale = layout.scale;
        let pad = theme.widget_pad * scale;
        let pointer = snapshot.pointer;
        // The groups rise into place and fade in one after another as the panel opens
        // ([`Theme::settings_wave_ms`]); a live list only.
        // The panel brings the list in first: the wave starts once a good part of it shows.
        let wave_start = self.wave_start_ns + Theme::ns(theme.settings_panel_ms) / 4;
        let wave_on = self.wave_on && theme.animations != Animations::Off;
        let wave_ns = Theme::ns(theme.settings_wave_ms);
        let stagger = Theme::ns(theme.settings_wave_stagger_ms);
        let rise = theme.settings_wave_rise * scale;
        // Rows that came into a search's results fade in and rise, shortly.
        let row_in = self.row_in_ns;
        let results_ns = Theme::ns(theme.settings_results_ms);
        let results_rise = theme.settings_results_rise * scale;
        let arrive = |row: usize| -> (f32, f32) {
            if ghost || theme.animations == Animations::Off || row_in[row] == u64::MAX {
                return (0.0, 1.0);
            }
            let t = progress(row_in[row], now_ns, results_ns);
            ((1.0 - ease_out_cubic(t)) * results_rise, ease_out_cubic(t))
        };
        let wave = |n: usize| -> (f32, f32) {
            if ghost || !wave_on {
                return (0.0, 1.0);
            }
            let t = progress(
                wave_start + n.min(WAVE_GROUPS) as u64 * stagger,
                now_ns,
                wave_ns,
            );
            // A light spring overshoot of the rise in the full mode only.
            let dy = if rise > 0.0 {
                (1.0 - ease_out_back(t)) * rise
            } else {
                0.0
            };
            (dy, ease_out_cubic(t))
        };
        // The open list is drawn last, in a layer of its own over the rows' texts, so what it
        // lies over stays drawn and shows through its shadow.
        let mut open_row = None;
        let mut help_tip = None;
        let mut any = false;
        let cell = layout.cell();
        let dot_ns = Theme::ns(theme.changed_dot_ms);
        // The reset pill slides out of the card's edge on the row it comes to while the
        // pointer is on the row (or the keys have it), and back where it was.
        let slide_ns = Theme::ns(theme.control_slide_ms);
        let reset_alpha = if ghost {
            0.0
        } else {
            if snapshot.reset_row.is_some() && snapshot.reset_row != self.reset_last {
                self.reset_fade = Towards::rest(0.0, now_ns);
            }
            if snapshot.reset_row.is_some() {
                self.reset_last = snapshot.reset_row;
            }
            let out = snapshot.reset_row.is_some() && snapshot.reset_open;
            self.reset_fade
                .aim(f32::from(u8::from(out)), now_ns, slide_ns, ease_out_quint);
            self.reset_fade.at(now_ns, slide_ns, ease_out_quint)
        };
        // The rise starts with the first group in view and goes down the list: each group's
        // place in that order, 0 for those out of view.
        let ranks = self.wave_ranks(snapshot, layout);
        // Section headers: the accent square with the section's icon, then its name.
        for (section, header) in snapshot.headers.iter().enumerate().take(self.headers.len()) {
            let Some(slot) = header.map(usize::from) else {
                continue;
            };
            // The heading rises and fades in with the first card under it.
            let first_card = in_order(snapshot, self.meta.len())
                .filter(|i| !snapshot.hidden[*i] && snapshot.edges[*i] & EDGE_FIRST != 0)
                .enumerate()
                .filter(|(_, i)| usize::from(snapshot.slots[*i]) > slot)
                .min_by_key(|(_, i)| snapshot.slots[*i])
                .map_or(0, |(n, _)| n);
            let (dy, alpha) = wave(ranks[first_card.min(MAX_ROWS - 1)].into());
            let layout = &layout.lifted(dy);
            let opacity = opacity * alpha;
            if snapshot.searching || !layout.touches(slot, SECTION_HEAD_CELLS) {
                continue;
            }
            if theme.ui_stable {
                self.push_stable_section(text, glyphs, layout, slot, section, opacity);
                continue;
            }
            let rect = layout.section_header(slot);
            let side = theme.settings_section_icon * scale;
            let square = Rect {
                x: rect.x + layout.card_pad(),
                y: rect.y + (rect.height - side) / 2.0,
                width: side,
                height: side,
            };
            draw(
                shapes,
                white,
                &square,
                faded(theme.accent, opacity),
                Look::Round,
                &theme,
                scale,
            );
            icons::push_icon(
                text,
                glyphs,
                &square,
                ICON_SHARE,
                faded(theme.text, opacity),
                icons::icon(section),
                &theme,
            );
            let name = Rect {
                x: square.x + side + pad,
                ..rect
            };
            push_left(
                text,
                &self.headers[section],
                &name,
                0.0,
                faded(theme.text, opacity),
                glyphs,
                &theme,
            );
        }
        // The cards, under the rows: one per group of the rows shown, with its title. A card
        // partly out of the list is drawn whole and cut by the layer's clip.
        self.animate_folds(snapshot, layout.cell(), now_ns);
        let mut first = None;
        let mut first_row = 0;
        // The groups counted in the order they stand in the list.
        let mut card_n = 0_usize;
        // The rise starts with the first group in view and goes down the list: each group's
        // place in that order, 0 for those out of view.
        for i in in_order(snapshot, self.meta.len()) {
            any |= !snapshot.hidden[i];
            if snapshot.hidden[i] {
                continue;
            }
            let slot = usize::from(snapshot.slots[i]);
            let edges = snapshot.edges[i];
            if edges & EDGE_FIRST != 0 {
                first = Some(slot);
                first_row = i;
            }
            if edges & EDGE_LAST == 0 {
                continue;
            }
            let Some(first) = first.take() else {
                continue;
            };
            let cells = match self.stable_cells(snapshot, i) {
                Some(cells) => cells,
                None => {
                    view_cells(
                        &self.views[i],
                        self.hint_shown(snapshot, i),
                        snapshot.short_hint[i],
                    ) + snapshot.grow[i].total()
                        + extra_cells(snapshot, i)
                }
            };
            let (dy, alpha) = wave(ranks[card_n.min(MAX_ROWS - 1)].into());
            card_n += 1;
            // A card of results that are all new arrives with them.
            let (arrive_dy, arrive_alpha) = if arrive(first_row).1 < 1.0 && arrive(i).1 < 1.0 {
                arrive(first_row)
            } else {
                (0.0, 1.0)
            };
            let (shift_first, shift_last) = (self.shift[first_row], self.shift[i]);
            let layout = &layout.lifted(dy + arrive_dy + shift_first);
            let opacity = opacity * alpha * arrive_alpha;
            // A card wholly outside the list is left out.
            let mut card = layout.card_with(first, snapshot.heads[first_row], slot, cells);
            // An accordion opening or closing inside the card grows or shrinks it.
            card.height = (card.height + shift_last - shift_first).max(0.0);
            if card.y + card.height <= content.y || card.y >= content.y + content.height {
                continue;
            }
            // The unsaved bar is a card of its own look.
            if matches!(&self.views[first_row], RowView::Tablet(t) if t.kind == TabletKind::Unsaved)
            {
                continue;
            }
            if theme.ui_stable {
                let head = snapshot.heads[first_row];
                self.push_stable_group(
                    shapes, text, glyphs, white, layout, snapshot, first, head, i, slot, cells,
                    opacity,
                );
                continue;
            }
            draw(
                shapes,
                white,
                &card,
                faded(theme.bg[1], opacity),
                Look::Radius(SETTINGS_CARD_RADIUS),
                &theme,
                scale,
            );
            let title = layout.group_title(first);
            // A card of filters says how many are on, at its title's right end.
            if let RowView::Tablet(t) = &self.views[first_row]
                && t.kind == TabletKind::Filter
                && !snapshot.searching
            {
                let counter = &t.lines[2];
                push_left(
                    text,
                    counter,
                    &title,
                    title.width - counter.layout.width(),
                    faded(theme.disabled_text, opacity),
                    glyphs,
                    &theme,
                );
            }
            let titles = if snapshot.searching {
                &self.path_lines
            } else {
                &self.group_lines
            };
            if let Some(line) = titles.get(usize::from(snapshot.groups[i])) {
                push_left(
                    text,
                    line,
                    &title,
                    0.0,
                    faded(theme.disabled_text, opacity),
                    glyphs,
                    &theme,
                );
                // A group of actions with two plates names the columns on its title line.
                if snapshot.columns[first_row] == 2 {
                    for (column, name) in [(2, &self.keys.primary), (1, &self.keys.alternative)] {
                        let plate = layout.plate(first, column);
                        let over = Rect {
                            x: plate.x,
                            width: plate.width,
                            ..title
                        };
                        self.push_centred(
                            text,
                            glyphs,
                            name,
                            &over,
                            faded(theme.disabled_text, opacity),
                        );
                    }
                }
            }
        }
        self.indicator_drawn = false;
        let band = if ghost {
            RowBand {
                show: false,
                keys: 0.0,
                fade: 0.0,
            }
        } else {
            self.row_band(snapshot, layout, now_ns)
        };
        let mut row_card = 0_usize;
        let press = Self::pin_press(snapshot, now_ns, &theme).filter(|_| !ghost);
        let mut pressed_text = None;
        for i in in_order(snapshot, self.meta.len()) {
            apply_pin_feedback(shapes, text, pressed_text.take());
            let slot = usize::from(snapshot.slots[i]);
            if snapshot.hidden[i] {
                continue;
            }
            if snapshot.edges[i] & EDGE_FIRST != 0 {
                row_card += 1;
            }
            let (dy, alpha) = wave(ranks[row_card.saturating_sub(1).min(MAX_ROWS - 1)].into());
            let (arrive_dy, arrive_alpha) = arrive(i);
            let layout = &layout.lifted(dy + arrive_dy + self.shift[i]);
            let opacity = opacity * alpha * arrive_alpha;
            // The open sound's header and settings stand on one plate. Drawn before the
            // header is culled: its settings may still be in view.
            if let RowView::Tablet(t) = &self.views[i]
                && t.play
                && snapshot.subs[i] == 1
                && snapshot.fold[i] > 0
            {
                let open = t
                    .expand
                    .at(now_ns, Theme::ns(theme.row_fade_ms), ease_out_cubic);
                push_sound_plate(
                    shapes,
                    white,
                    &theme,
                    layout,
                    slot,
                    f32::from(snapshot.fold[i]) * open,
                    opacity * open,
                );
            }
            let (first_guest, guests) = snapshot.guests;
            let guest = (first_guest..first_guest + guests).contains(&(i as u16));
            let nested = guest.then(|| layout.nested());
            let layout = nested.as_ref().unwrap_or(layout);
            let hinted = self.hint_shown(snapshot, i);
            let grow = snapshot.grow[i];
            let renaming = snapshot.rename.is_some_and(|r| r.row == i);
            let cells = match self.stable_cells(snapshot, i) {
                Some(cells) => cells,
                None => {
                    view_cells(&self.views[i], hinted, snapshot.short_hint[i])
                        + grow.total()
                        + extra_cells(snapshot, i)
                        + if renaming {
                            rename_cells(snapshot.rename_error.is_some())
                        } else {
                            0
                        }
                }
            };
            if matches!(self.views[i], RowView::Preview) {
                // The preview spans several lines and shows as soon as any of them is in the
                // content area, not only when its first line is.
                if preview_share(layout, slot) > 0.0 {
                    let rect = Rect {
                        height: (PREVIEW_LINES as f32 * f32::from(NOTE_CELLS) * cell).max(0.0),
                        ..layout.inner(slot, NOTE_CELLS)
                    };
                    push_preview(
                        shapes,
                        white,
                        &rect,
                        &snapshot.preview,
                        &theme,
                        scale,
                        opacity,
                    );
                }
                continue;
            }
            if matches!(self.views[i], RowView::Strip) {
                if layout.touches(slot, cells) {
                    if let Some((_, editor)) = snapshot.toolbar_editor.filter(|(row, _)| *row == i)
                    {
                        let rect = layout.inner(slot, cells);
                        draw(
                            shapes,
                            white,
                            &rect,
                            faded(theme.bg[0], opacity),
                            Look::Round,
                            &theme,
                            scale,
                        );
                        let order = editor.order.unwrap_or_else(|| {
                            crate::toolbar::ToolbarOrder::new([], usize::from(editor.count))
                        });
                        let bounds = crate::toolbar::EditorLayout::new(
                            rect,
                            layout.content(),
                            screen.height,
                            &theme,
                            &order,
                            usize::from(editor.count),
                        )
                        .with_positions(editor.positions, editor.factor);
                        let label = editor
                            .selected
                            .and_then(|pin| self.labels.get(usize::from(editor.pins[pin])));
                        self.toolbar_editor.push(
                            shapes,
                            text,
                            glyphs,
                            &editor,
                            label,
                            &bounds,
                            &theme,
                            opacity,
                            (!ghost).then_some(snapshot.pointer),
                            white,
                            now_ns,
                        );
                    } else if let Some(strip) =
                        self.push_strip(shapes, white, layout, i, snapshot, opacity)
                    {
                        artwork(shapes, &strip);
                        if !ghost {
                            self.strip = Some(strip);
                        }
                    }
                }
                continue;
            }
            if !layout.touches(slot, cells) {
                continue;
            }
            if let Some((row, size)) = press
                && row == i
            {
                let centre = layout.inner(slot, cells).centre();
                pressed_text = Some((
                    (shapes.len(), text.len()),
                    Affine::about(centre, size, 0.0, [0.0; 2]),
                ));
            }
            // The settings of an open filter are rows like any: they fade in with it.
            let opacity = if snapshot.subs[i] == 2 {
                let open = self.filter_open(snapshot, i, now_ns);
                opacity * open
            } else {
                opacity
            };
            if theme.ui_stable {
                let hover = if i == snapshot.focus { band.fade } else { 0.0 };
                if self.push_stable_row(
                    shapes,
                    text,
                    glyphs,
                    white,
                    layout,
                    snapshot,
                    i,
                    (slot, cells),
                    opacity,
                    hover,
                    &mut open_row,
                ) {
                    continue;
                }
            }
            if let RowView::Tablet(view) = &mut self.views[i] {
                if view.play {
                    let changed = f32::from(u8::from(snapshot.changed[i]));
                    view.dot = if ghost {
                        changed
                    } else {
                        self.dots[i].aim(changed, now_ns, dot_ns, ease_out_cubic);
                        self.dots[i].at(now_ns, dot_ns, ease_out_cubic)
                    };
                }
                let opacity = if view.kind == TabletKind::Unsaved {
                    opacity
                        * view
                            .expand
                            .at(now_ns, Theme::ns(theme.row_fade_ms), ease_out_cubic)
                } else {
                    opacity
                };
                let mut paint = Paint {
                    shapes,
                    text,
                    glyphs,
                    white,
                    theme: &theme,
                    scale,
                    opacity,
                    pointer,
                    now_ns,
                    focused: i == snapshot.focus && snapshot.keyboard_focus,
                };
                view.push(
                    &mut paint,
                    &mut self.type_setter,
                    layout,
                    slot,
                    &snapshot.widgets[i],
                    snapshot.chip_box[i],
                );
                continue;
            }
            let boxes = self.row_boxes(layout, i, slot, hinted, snapshot.short_hint[i], grow);
            if matches!(self.views[i], RowView::Note) {
                // The whole line, left-aligned; there is no theme token for a warning.
                push_left(
                    text,
                    &self.labels[i],
                    &boxes.inner,
                    0.0,
                    faded(theme.disabled_text, opacity),
                    glyphs,
                    &theme,
                );
                continue;
            }
            if let RowView::Status(status) = &mut self.views[i] {
                // The line at the left, the badge at the right end, centred on the line.
                push_left(
                    text,
                    &self.labels[i],
                    &boxes.inner,
                    0.0,
                    faded(theme.text, opacity),
                    glyphs,
                    &theme,
                );
                let RowWidget::Status(shown) = snapshot.widgets[i] else {
                    continue;
                };
                status.push(
                    shapes,
                    text,
                    glyphs,
                    &boxes.inner,
                    shown,
                    &theme,
                    scale,
                    opacity,
                    white,
                    now_ns,
                );
                continue;
            }
            if matches!(self.views[i], RowView::Bind) {
                // The line holding the focus (its plates are one stop) takes the mark.
                let focus = snapshot.focus;
                let line_focus = focus < snapshot.len
                    && !snapshot.hidden[focus]
                    && snapshot.slots[focus] == snapshot.slots[i];
                let mark = (line_focus && snapshot.columns[i] != 1).then(|| {
                    let row = layout.row_cells(slot, TOGGLE_CELLS);
                    self.animated(row, snapshot.scroll * cell, now_ns)
                });
                self.push_bind(
                    shapes, text, glyphs, layout, snapshot, i, mark, opacity, white, now_ns,
                );
                continue;
            }
            if matches!(self.views[i], RowView::Nav(_)) {
                self.push_nav(shapes, text, glyphs, layout, snapshot, i, opacity, white);
                continue;
            }
            let focused = i == snapshot.focus && snapshot.keyboard_focus;
            let hover_at = ButtonInput::PointerMove {
                x: pointer[0],
                y: pointer[1],
            };
            match &mut self.views[i] {
                RowView::Action(view) => {
                    // A big button: no name above it, its own focus ring and hold bar.
                    let bounds = ButtonLayout::new(layout.button_g(slot, grow), scale);
                    let mut state = match &snapshot.widgets[i] {
                        RowWidget::Hold(held) => *held,
                        RowWidget::Primary => Button::new(ButtonKind::Primary),
                        _ => Button::new(ButtonKind::Normal),
                    };
                    if !matches!(snapshot.widgets[i], RowWidget::Hold(_)) {
                        state.input(hover_at, &bounds, now_ns);
                    }
                    state.set_focused(focused);
                    view.set_theme(&self.theme);
                    view.set_busy(snapshot.busy.contains(&Some(i as u16)), now_ns);
                    view.push(
                        shapes, text, glyphs, &state, &bounds, opacity, white, now_ns,
                    );
                    continue;
                }
                RowView::SkinActions(view) => {
                    if let RowWidget::SkinActions(state) = &snapshot.widgets[i] {
                        view.set_theme(&self.theme);
                        view.push(
                            shapes, text, glyphs, layout, slot, grow, state, focused, &theme,
                            opacity, white, now_ns,
                        );
                    }
                    continue;
                }
                RowView::Tile(view) => {
                    let bounds = ButtonLayout::new(layout.tile(slot), scale);
                    let mut tile = LinkTile::new();
                    tile.button.input(hover_at, &bounds, now_ns);
                    tile.button.set_focused(focused);
                    view.set_theme(&self.theme);
                    view.push(shapes, text, glyphs, &tile, &bounds, opacity, white, now_ns);
                    continue;
                }
                _ => {}
            }
            let (head, tail) = self.band_rows(snapshot, snapshot.focus);
            if i == head && band.show {
                let row = layout.row_cells(slot, self.span_cells(snapshot, head, tail));
                let fill = self.animated(row, snapshot.scroll * cell, now_ns);
                push_row_state(
                    shapes, white, &theme, &fill, band.keys, band.fade, cell, opacity, scale,
                );
            }
            let disabled = snapshot.disabled[i];
            let label_colour = if disabled {
                theme.disabled_text
            } else {
                theme.text
            };
            push_marks(
                shapes,
                white,
                &self.labels[i],
                &boxes.label,
                &self.marks[i].label,
                faded(theme.highlight, opacity * MARK_OPACITY),
                scale,
            );
            push_left(
                text,
                &self.labels[i],
                &boxes.label,
                0.0,
                faded(label_colour, opacity),
                glyphs,
                &theme,
            );
            let widget_opacity = if disabled {
                opacity * DISABLED_OPACITY
            } else {
                opacity
            };
            if let Some(badge) = boxes.badge {
                let flash = if ghost {
                    0.0
                } else {
                    self.restart_flash(i, value_key(&snapshot.widgets[i]), now_ns)
                };
                self.badge.push_flashing(
                    shapes, text, glyphs, badge.x, badge.y, scale, opacity, flash, white,
                );
            }
            if let (Some(mark), Some(tip)) = (boxes.help, self.help[i].as_mut()) {
                let at = TooltipLayout::new(mark.x, mark.y, [0.0; 2], screen, &theme, scale);
                let hover = mark.contains(pointer[0], pointer[1]);
                tip.push_mark(shapes, text, glyphs, hover, &at, opacity, white);
                if hover && !ghost {
                    help_tip = Some((i, mark, opacity));
                }
            }
            let changed = f32::from(u8::from(snapshot.changed[i]));
            let dot = if ghost {
                changed
            } else {
                self.dots[i].aim(changed, now_ns, dot_ns, ease_out_cubic);
                self.dots[i].at(now_ns, dot_ns, ease_out_cubic)
            };
            if dot > 0.0 && !theme.ui_stable {
                // The accent dot after the name, fading in and out with the change; the reset
                // button at the line's right end while the row holds the focus.
                let size = theme.changed_dot_size * scale;
                push_changed_dot(
                    shapes,
                    white,
                    [boxes.tail + pad / 2.0 + size / 2.0, boxes.line_cy],
                    &theme,
                    scale,
                    opacity * dot,
                );
            }
            let reset_here = snapshot.reset_row == Some(i)
                || (!ghost
                    && snapshot.reset_row.is_none()
                    && self.reset_last == Some(i)
                    && reset_alpha > 0.0);
            if reset_here && reset_alpha > 0.0 && !theme.ui_stable {
                self.push_reset_pill(
                    shapes,
                    text,
                    glyphs,
                    layout,
                    slot,
                    cells,
                    snapshot,
                    opacity,
                    reset_alpha,
                    white,
                    now_ns,
                );
            }
            let widget = layout.widget_g(slot, grow);
            match (&mut self.views[i], &snapshot.widgets[i]) {
                (RowView::Key, RowWidget::Key(key)) => {
                    let colour = if key.is_listening() {
                        theme.button_hover_fill
                    } else {
                        theme.button_fill
                    };
                    let colour = faded(colour, opacity);
                    let edge = Rect {
                        y: widget.y + KEY_EDGE * scale,
                        ..widget
                    };
                    draw(
                        shapes,
                        white,
                        &edge,
                        faded(theme.bg[0], opacity),
                        Look::Radius(SETTINGS_PLATE_RADIUS),
                        &theme,
                        scale,
                    );
                    draw(
                        shapes,
                        white,
                        &widget,
                        colour,
                        Look::Radius(SETTINGS_PLATE_RADIUS),
                        &theme,
                        scale,
                    );
                    let text_colour = faded(theme.text, opacity);
                    let shown = if key.is_listening() {
                        self.keys.prompt.layout.width()
                    } else {
                        self.keys.width(key.value())
                    };
                    let offset = ((widget.width - shown) / 2.0).max(0.0);
                    if key.is_listening() {
                        push_left(
                            text,
                            &self.keys.prompt,
                            &widget,
                            offset,
                            text_colour,
                            glyphs,
                            &theme,
                        );
                    } else {
                        self.keys.push(
                            text,
                            key.value(),
                            &widget,
                            offset,
                            text_colour,
                            glyphs,
                            &theme,
                        );
                    }
                }
                (RowView::Toggle(view), RowWidget::Toggle(toggle)) => {
                    let bounds = ToggleLayout::new(boxes.inner, &theme, scale);
                    view.push_at(shapes, toggle, &bounds, widget_opacity, white, now_ns);
                }
                (RowView::Slider(view), RowWidget::Slider(slider)) => {
                    let bounds = layout.slider(slot, grow);
                    // A disabled slider is dimmed, its knob stays opaque.
                    view.set_dim(if disabled { DISABLED_OPACITY } else { 1.0 });
                    view.push(
                        shapes, text, glyphs, slider, &bounds, opacity, white, now_ns,
                    );
                }
                (RowView::Field(view), RowWidget::Numbers(field)) => {
                    let bounds = layout.entry_field(slot);
                    let [x, y] = snapshot.pointer;
                    let at = FieldPose {
                        bounds,
                        below: layout.entry_line(slot),
                        scale,
                        hover: bounds.contains(x, y) && layout.in_content(x, y),
                        focused,
                        opacity: widget_opacity,
                    };
                    let hints = snapshot.hotkey_hints;
                    view.push(shapes, text, glyphs, &theme, field, hints, &at, white);
                }
                (RowView::Dropdown(_), RowWidget::Dropdown(_))
                    if snapshot.rename.is_some_and(|r| r.row == i) =>
                {
                    let Some(rename) = snapshot.rename else {
                        continue;
                    };
                    if self.rename_error.as_ref().map(Arc::as_ptr)
                        != snapshot.rename_error.as_ref().map(Arc::as_ptr)
                    {
                        self.rename_error.clone_from(&snapshot.rename_error);
                        self.rename_field
                            .set_error_text(snapshot.rename_error.as_deref().unwrap_or(""));
                    }
                    let [keys, error] = layout.rename_lines(slot, grow);
                    let mut at = TextFieldLayout::new(widget, false, &theme, scale);
                    at.error = Rect {
                        x: error.x + pad,
                        ..error
                    };
                    self.rename_field.set_theme(&self.theme);
                    self.rename_field.push(
                        shapes,
                        text,
                        glyphs,
                        &rename.field,
                        &at,
                        widget_opacity,
                        white,
                        now_ns,
                    );
                    let small = pad / 2.0;
                    let mut x = keys.x + pad;
                    for (key, what) in self.rename_keys.iter().zip(&self.rename_texts) {
                        let plate = Rect {
                            x,
                            y: keys.y + (keys.height - key.layout.height() - small) / 2.0,
                            width: key.layout.width() + 2.0 * small,
                            height: key.layout.height() + small,
                        };
                        draw(
                            shapes,
                            white,
                            &plate,
                            faded(theme.bg[3], opacity),
                            Look::Round,
                            &theme,
                            scale,
                        );
                        push_left(
                            text,
                            key,
                            &plate,
                            small,
                            faded(theme.text, opacity),
                            glyphs,
                            &theme,
                        );
                        x += plate.width + small;
                        let label = Rect {
                            x,
                            width: what.layout.width(),
                            ..plate
                        };
                        push_left(
                            text,
                            what,
                            &label,
                            0.0,
                            faded(theme.disabled_text, opacity),
                            glyphs,
                            &theme,
                        );
                        x += label.width + pad;
                    }
                }
                (RowView::Dropdown(view), RowWidget::Dropdown(dropdown)) => {
                    if dropdown.is_open() || view.is_showing() {
                        // Drawn with its list in the layer over the rows.
                        open_row = Some(i);
                    } else {
                        let bounds = layout.dropdown_at_g(slot, dropdown.count(), grow);
                        view.set_theme(&self.theme);
                        view.set_live(snapshot.live);
                        if let Some((row, (labels, sources))) = &snapshot.picker_texts
                            && *row == i
                        {
                            view.set_picker_texts(labels, sources);
                        }
                        view.push(
                            shapes, text, glyphs, dropdown, &bounds, opacity, white, now_ns,
                        );
                    }
                }
                (RowView::Segmented(view), RowWidget::Segmented(segmented)) => {
                    let bounds = if segmented.is_bare() {
                        layout.segmented_bare(slot, segmented.count())
                    } else {
                        layout.segmented_at_g(slot, segmented.count(), grow)
                    };
                    view.set_theme(&self.theme);
                    view.push(
                        shapes, text, glyphs, segmented, &bounds, opacity, white, now_ns,
                    );
                }
                _ => {}
            }
            if hinted {
                for (n, (line, rect)) in self.hints[i].iter().zip(boxes.hints).enumerate() {
                    if rect.width > 0.0 {
                        push_marks(
                            shapes,
                            white,
                            line,
                            &rect,
                            &self.marks[i].hints[n],
                            faded(theme.highlight, opacity * MARK_OPACITY),
                            scale,
                        );
                        push_left(
                            text,
                            line,
                            &rect,
                            0.0,
                            faded(theme.disabled_text, opacity),
                            glyphs,
                            &theme,
                        );
                    }
                }
            }
        }
        apply_pin_feedback(shapes, text, pressed_text);
        if !ghost && !self.indicator_drawn {
            self.indicator.live = false;
            if band.fade > 0.0 {
                // The band fades out where it was.
                let at = self.indicator.at(now_ns, Theme::ns(theme.control_slide_ms));
                let scrolled = snapshot.scroll * cell;
                let fill = Rect {
                    y: at.y - scrolled,
                    ..at
                };
                push_row_state(
                    shapes, white, &theme, &fill, band.keys, band.fade, cell, opacity, scale,
                );
            }
        }
        if snapshot.searching && !any {
            push_left(
                text,
                &self.no_results,
                &Rect {
                    height: theme.widget_height * scale,
                    ..layout.content()
                },
                pad,
                faded(theme.disabled_text, opacity),
                glyphs,
                &theme,
            );
        }
        ListLayers { open_row, help_tip }
    }

    /// How much (0 to 1) of the glow of row `i`'s restart badge shows: it flashes when the
    /// value of the row changes. `key` is [`value_key`] of the row's widget.
    fn restart_flash(&mut self, i: usize, key: u64, now_ns: u64) -> f32 {
        let entry = &mut self.flash[i];
        if entry.0 == u64::MAX {
            // First sight of the row: nothing changed.
            entry.0 = key;
        } else if entry.0 != key {
            *entry = (key, now_ns);
        }
        if entry.1 == u64::MAX {
            return 0.0;
        }
        let t = progress(entry.1, now_ns, Theme::ns(self.theme.restart_flash_ms));
        if t >= 1.0 { 0.0 } else { 1.0 - t }
    }

    /// The place of each group in the opening wave, by group in list order: 0 for a group out
    /// of view and for the first one in view, 1 for the next one down the list, and so on.
    /// The groups stand in the list by section, not in the order of the rows, so they are
    /// ranked by where they are. Does not allocate.
    pub(crate) fn wave_ranks(
        &self,
        snapshot: &SettingsSnapshot,
        layout: &SettingsLayout,
    ) -> [u8; MAX_ROWS] {
        let content = layout.content();
        // The first slot of each group and whether it is in view.
        let mut groups = [(0_u16, false); MAX_ROWS];
        let (mut count, mut first) = (0_usize, 0_usize);
        for i in in_order(snapshot, self.meta.len()) {
            if snapshot.hidden[i] {
                continue;
            }
            let slot = usize::from(snapshot.slots[i]);
            if snapshot.edges[i] & EDGE_FIRST != 0 {
                first = slot;
            }
            if snapshot.edges[i] & EDGE_LAST == 0 {
                continue;
            }
            let cells = match self.stable_cells(snapshot, i) {
                Some(cells) => cells,
                None => {
                    view_cells(
                        &self.views[i],
                        self.hint_shown(snapshot, i),
                        snapshot.short_hint[i],
                    ) + snapshot.grow[i].total()
                        + extra_cells(snapshot, i)
                }
            };
            let card = layout.card(first, slot, cells);
            let seen = card.y + card.height > content.y && card.y < content.y + content.height;
            groups[count.min(MAX_ROWS - 1)] = (first as u16, seen);
            count += 1;
        }
        let count = count.min(MAX_ROWS);
        let mut ranks = [0_u8; MAX_ROWS];
        for g in 0..count {
            let (start, seen) = groups[g];
            if seen {
                let before = groups[..count]
                    .iter()
                    .filter(|(other, other_seen)| *other_seen && *other < start)
                    .count();
                ranks[g] = before.min(usize::from(u8::MAX)) as u8;
            }
        }
        ranks
    }

    /// The rows one band covers when row `row` is focused, first and last: a slider without
    /// a name shares it with the row it belongs to, the one above.
    fn band_rows(&self, snapshot: &SettingsSnapshot, row: usize) -> (usize, usize) {
        let bare = |i: usize| {
            i < snapshot.len
                && !snapshot.hidden[i]
                && matches!(self.views.get(i), Some(RowView::Field(_)))
        };
        if row > 0 && bare(row) {
            (row - 1, row)
        } else if bare(row + 1) {
            (row, row + 1)
        } else {
            (row, row)
        }
    }

    /// The cells the rows `head` to `tail` take together.
    fn span_cells(&self, snapshot: &SettingsSnapshot, head: usize, tail: usize) -> u16 {
        (head..=tail)
            .map(|i| {
                let hinted = self.hint_shown(snapshot, i);
                self.stable_cells(snapshot, i).unwrap_or_else(|| {
                    view_cells(&self.views[i], hinted, snapshot.short_hint[i])
                        + snapshot.grow[i].total()
                        + extra_cells(snapshot, i)
                })
            })
            .sum()
    }

    /// The band of the focused row: with the keys' focus it shows always, with the pointer's
    /// while the pointer is over the row; it fades in and out ([`Theme::row_fade_ms`]).
    fn row_band(
        &mut self,
        snapshot: &SettingsSnapshot,
        layout: &SettingsLayout,
        now_ns: u64,
    ) -> RowBand {
        let focus = snapshot.focus;
        let own = |view: &RowView| {
            matches!(
                view,
                RowView::Action(_)
                    | RowView::Tile(_)
                    | RowView::Bind
                    | RowView::Nav(_)
                    | RowView::Tablet(_)
                    | RowView::Note
                    | RowView::Status(_)
                    | RowView::Preview
                    | RowView::Strip
            )
        };
        let mut show = false;
        if focus < snapshot.len.min(self.meta.len())
            && !snapshot.hidden[focus]
            && !own(&self.views[focus])
        {
            let slot = usize::from(snapshot.slots[focus]);
            let cells = self.span_cells(snapshot, focus, focus);
            let (head, tail) = self.band_rows(snapshot, focus);
            let band_row = layout.row_cells(
                usize::from(snapshot.slots[head]),
                self.span_cells(snapshot, head, tail),
            );
            let [x, y] = snapshot.pointer;
            // The reset pill is part of its row: pointing at it keeps the row's band.
            let content = layout.content();
            let on_pill = snapshot.reset_row == Some(focus)
                && snapshot.reset_open
                && layout.reset_pill(slot, cells).contains(x, y)
                && y >= content.y
                && y < content.y + content.height;
            show = layout.fraction(slot, cells) >= WHOLE_ROW
                && (snapshot.keyboard_focus
                    || on_pill
                    || (band_row.contains(x, y) && layout.in_content(x, y)));
        }
        let fade_ns = Theme::ns(self.theme.row_fade_ms);
        self.band_fade
            .aim(f32::from(u8::from(show)), now_ns, fade_ns, ease_out_cubic);
        // The look follows the input last used, but not while the band is fading out.
        if show {
            self.band_keys.aim(
                f32::from(u8::from(snapshot.keyboard_focus)),
                now_ns,
                fade_ns,
                ease_out_cubic,
            );
        }
        RowBand {
            show,
            keys: self.band_keys.at(now_ns, fade_ns, ease_out_cubic),
            fade: self.band_fade.at(now_ns, fade_ns, ease_out_cubic),
        }
    }

    /// Where the focus mark of the row whose fill is `fill` is drawn at `now_ns`: sliding
    /// from the previous row's. `scrolled` is how far the list is scrolled, in pixels.
    pub(super) fn animated(&mut self, fill: Rect, scrolled: f32, now_ns: u64) -> Rect {
        let duration = Theme::ns(self.theme.control_slide_ms);
        self.indicator_drawn = true;
        let at = self.indicator.follow(
            Rect {
                y: fill.y + scrolled,
                ..fill
            },
            now_ns,
            duration,
        );
        Rect {
            y: at.y - scrolled,
            ..at
        }
    }

    /// Sets, for every row, how far an opening or closing accordion (or the unsaved bar
    /// coming or going) has not yet moved it: the rows below one stand where the animation
    /// has them, while the layout is already the final one. Does not allocate.
    fn animate_folds(&mut self, snapshot: &SettingsSnapshot, cell: f32, now_ns: u64) {
        let ns = Theme::ns(self.theme.row_fade_ms);
        let mut acc = 0.0_f32;
        let mut child_acc = 0.0_f32;
        let rows = snapshot.len.min(self.views.len()).min(self.shift.len());
        for i in in_order(snapshot, rows) {
            let mut mine = acc;
            if let RowView::Tablet(t) = &mut self.views[i] {
                match t.kind {
                    TabletKind::Filter => {
                        // The layout keeps a closing filter's settings until they have faded.
                        let open = f32::from(u8::from(snapshot.subs[i] == 1));
                        let want =
                            matches!(&snapshot.widgets[i], RowWidget::Filter(f) if f.expanded);
                        t.expand
                            .aim(f32::from(u8::from(want)), now_ns, ns, ease_out_cubic);
                        let now = t.expand.at(now_ns, ns, ease_out_cubic);
                        child_acc = acc;
                        acc += (now - open) * f32::from(snapshot.fold[i]) * cell;
                    }
                    TabletKind::Unsaved => {
                        let shown = f32::from(u8::from(!snapshot.hidden[i]));
                        t.expand.aim(shown, now_ns, ns, ease_out_cubic);
                        let now = t.expand.at(now_ns, ns, ease_out_cubic);
                        let whole =
                            f32::from(t.cells + crate::settings_screen::GROUP_TAIL_CELLS) * cell;
                        acc += (now - shown) * whole;
                    }
                    _ => {}
                }
            }
            if snapshot.subs[i] == 2 {
                mine = child_acc;
            }
            self.shift[i] = mine;
        }
    }

    /// The reset pill of a row: `out` (0 to 1) of its width slid from under the card's edge, as
    /// high as the row's band; the bg2 fill, the dim icon, brighter under the pointer, and
    /// while it is held a pink fill rising from the bottom. Reduced motion fades it in place;
    /// no motion shows it at once. Does not allocate.
    #[allow(clippy::too_many_arguments)]
    fn push_reset_pill(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        layout: &SettingsLayout,
        slot: usize,
        cells: u16,
        snapshot: &SettingsSnapshot,
        opacity: f32,
        out: f32,
        white: AtlasRegion,
        now_ns: u64,
    ) {
        let theme = self.theme;
        let scale = layout.scale;
        let full = layout.reset_pill(slot, cells);
        if full.width <= 0.0 {
            return;
        }
        let reduced = theme.animations == Animations::Reduced;
        let shown = if reduced {
            full.width
        } else {
            full.width * out
        };
        let alpha = if reduced { out } else { 1.0 };
        let pill = Rect {
            width: shown,
            ..full
        };
        let radius = SETTINGS_TILE_RADIUS;
        let hover = full.contains(snapshot.pointer[0], snapshot.pointer[1]);
        let fill = if hover {
            theme.button_hover_fill
        } else {
            theme.button_fill
        };
        let opacity = opacity * alpha;
        // The left corners are square: a plain strip over the rounded ones.
        let squared = Rect {
            width: pill.width.min(radius * scale),
            ..pill
        };
        let held = snapshot
            .reset
            .hold()
            .map_or(0.0, |h| h.progress(now_ns).clamp(0.0, 1.0));
        let danger = faded(theme.error, opacity);
        for (rect, colour) in [
            (pill, faded(fill, opacity)),
            (squared, faded(fill, opacity)),
        ] {
            draw(
                shapes,
                white,
                &rect,
                colour,
                if rect.width == pill.width {
                    Look::Radius(radius)
                } else {
                    Look::Plain
                },
                &theme,
                scale,
            );
        }
        if held > 0.0 {
            let height = pill.height * held;
            let rise = Rect {
                y: pill.y + pill.height - height,
                height,
                ..pill
            };
            draw(
                shapes,
                white,
                &rise,
                danger,
                Look::Radius(radius.min(height / (2.0 * scale))),
                &theme,
                scale,
            );
            let flat = Rect {
                width: rise.width.min(radius * scale),
                ..rise
            };
            draw(shapes, white, &flat, danger, Look::Plain, &theme, scale);
        }
        // The icon slides with the pill and is white under the pointer or while held.
        let side = 1.75 * layout.cell();
        let icon = Rect {
            x: pill.x + pill.width - full.width / 2.0 - side / 2.0,
            y: full.y + (full.height - side) / 2.0,
            width: side,
            height: side,
        };
        let ink = if hover || held > 0.0 {
            Color::rgb(1.0, 1.0, 1.0)
        } else {
            theme.disabled_text
        };
        if out > 0.3 {
            icons::push_icon(
                text,
                glyphs,
                &icon,
                1.0,
                faded(ink, opacity * ((out - 0.3) / 0.7).clamp(0.0, 1.0)),
                icons::Icon::Reset,
                &theme,
            );
        }
    }

    /// How open the filter whose settings row `i` is shows: 0 to 1.
    fn filter_open(&self, snapshot: &SettingsSnapshot, i: usize, now_ns: u64) -> f32 {
        let ns = Theme::ns(self.theme.row_fade_ms);
        let mut header = None;
        for j in in_order(snapshot, self.views.len()).take_while(|j| *j != i) {
            if snapshot.subs[j] == 1 {
                header = Some(j);
            }
        }
        header
            .and_then(|j| match &self.views[j] {
                RowView::Tablet(t) => Some(t.expand.at(now_ns, ns, ease_out_cubic)),
                _ => None,
            })
            .unwrap_or(1.0)
    }

    /// Whether row `i` shows its hint line (the page's rows have no hint text: theirs is
    /// the listening line or the conflict).
    pub(super) fn hint_shown(&self, snapshot: &SettingsSnapshot, i: usize) -> bool {
        snapshot.hinted[i] && (matches!(self.views[i], RowView::Bind) || !self.hints[i].is_empty())
    }

    /// Draws `line` centred in `rect`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_centred(
        &self,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        line: &Line,
        rect: &Rect,
        colour: Color,
    ) {
        let offset = ((rect.width - line.layout.width()) / 2.0).max(0.0);
        push_left(text, line, rect, offset, colour, glyphs, &self.theme);
    }

    /// An outline of `colour` round `rect`.
    pub(super) fn push_outline(
        &self,
        shapes: &mut ShapeBatch,
        white: AtlasRegion,
        rect: &Rect,
        colour: Color,
        scale: f32,
    ) {
        shapes.push_shape(&Shape {
            radius: SETTINGS_PLATE_RADIUS * scale,
            outline: (self.theme.focus_ring_width * scale).max(1.0),
            ..Shape::new(
                white.texture,
                white.uv,
                [rect.x, rect.y],
                [rect.width, rect.height],
                colour,
            )
        });
    }

    /// The button that opens the key bindings page: icon, title, summary (the danger part
    /// in the error colour) and a chevron.
    #[allow(clippy::too_many_arguments)]
    fn push_nav(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        layout: &SettingsLayout,
        snapshot: &SettingsSnapshot,
        i: usize,
        opacity: f32,
        white: AtlasRegion,
    ) {
        let RowView::Nav(nav) = &self.views[i] else {
            return;
        };
        let theme = &self.theme;
        let (scale, cell) = (layout.scale, layout.cell());
        let pad = theme.widget_pad * scale;
        let slot = usize::from(snapshot.slots[i]);
        let inner = layout.inner(slot, NAV_CELLS);
        let height = (8.0 * cell).min(inner.height);
        let rect = Rect {
            y: inner.y + (inner.height - height) / 2.0,
            height,
            ..inner
        };
        let on = i == snapshot.focus || rect.contains(snapshot.pointer[0], snapshot.pointer[1]);
        draw(
            shapes,
            white,
            &rect,
            faded(theme.button_fill, opacity),
            Look::Radius(SETTINGS_TILE_RADIUS),
            theme,
            scale,
        );
        if on {
            // The accent's wash and outline: the button is the row's mark.
            draw(
                shapes,
                white,
                &rect,
                faded(
                    Color {
                        a: ROW_FOCUS_ALPHA,
                        ..theme.accent
                    },
                    opacity,
                ),
                Look::Radius(SETTINGS_TILE_RADIUS),
                theme,
                scale,
            );
            shapes.push_shape(&Shape {
                radius: SETTINGS_TILE_RADIUS * scale,
                outline: (theme.focus_ring_width * scale).max(1.0),
                ..Shape::new(
                    white.texture,
                    white.uv,
                    [rect.x, rect.y],
                    [rect.width, rect.height],
                    faded(theme.accent, opacity),
                )
            });
        }
        let side = (rect.height - 2.0 * pad).max(0.0);
        let square = Rect {
            x: rect.x + pad,
            y: rect.y + (rect.height - side) / 2.0,
            width: side,
            height: side,
        };
        draw(
            shapes,
            white,
            &square,
            faded(theme.accent, opacity),
            Look::Radius(SETTINGS_ICON_RADIUS),
            theme,
            scale,
        );
        let section = self.meta.get(i).map_or(0, |m| m.0);
        icons::push_icon(
            text,
            glyphs,
            &square,
            ICON_SHARE,
            faded(theme.text, opacity),
            nav.icon.unwrap_or_else(|| icons::icon(section)),
            theme,
        );
        let summary = &self.labels[i];
        let x = square.x + side + pad;
        let summary_height = if nav.danger.text.is_empty() {
            summary.layout.height()
        } else {
            summary.layout.height().max(nav.danger.layout.height())
        };
        let total = nav.title.layout.height() + summary_height;
        let y = rect.y + (rect.height - total) / 2.0;
        let title = Rect {
            x,
            y,
            width: (rect.x + rect.width - x).max(0.0),
            height: nav.title.layout.height(),
        };
        push_left(
            text,
            &nav.title,
            &title,
            0.0,
            faded(theme.text, opacity),
            glyphs,
            theme,
        );
        let sub = Rect {
            y: y + title.height,
            height: summary_height,
            ..title
        };
        push_left(
            text,
            summary,
            &sub,
            0.0,
            faded(theme.disabled_text, opacity),
            glyphs,
            theme,
        );
        if !nav.danger.text.is_empty() {
            // The layout drops the trailing space: put its width back.
            let space = if summary.text.ends_with(' ') {
                0.26 * theme.caption_size * scale
            } else {
                0.0
            };
            push_left(
                text,
                &nav.danger,
                &sub,
                summary.layout.width() + space,
                faded(theme.error, opacity),
                glyphs,
                theme,
            );
        }
        let arrow_size = theme.caption_size * scale;
        let at = Rect {
            x: rect.x + rect.width - pad - arrow_size,
            width: arrow_size,
            ..rect
        };
        let first = text.len();
        icons::push_icon(
            text,
            glyphs,
            &at,
            0.85,
            faded(theme.disabled_text, opacity),
            icons::Icon::ChevronLeft,
            theme,
        );
        let turn = Affine::about(at.centre(), 1.0, std::f32::consts::PI, [0.0, 0.0]);
        text.transform_from(first, &turn, [1.0; 4]);
    }
}
