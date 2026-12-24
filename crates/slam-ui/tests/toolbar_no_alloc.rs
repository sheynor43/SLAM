//! The toolbar's steady state does not touch the allocator (ADR-0168): its input on the
//! update side and `ToolbarView::push` on the draw side once warm, with a popup of each
//! widget kind open, tooltips and the clock changing.

use std::sync::Arc;

use slam_render::atlas::{AtlasRegion, UvRect};
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_render::textures::TextureId;
use slam_render::{Extent, Limits, Origin};
use slam_testkit::assert_no_alloc;
use slam_text::{FontRegistry, GlyphAtlasConfig, glyph_atlas};
use slam_ui::settings_screen::{
    RowKind, RowLabels, RowSpec, SettingsLabels, SettingsView, widget_of,
};
use slam_ui::theme::Theme;
use slam_ui::toolbar::{
    Anchor, ITEM_COUNT, ItemEase, ItemPos, MAX_PINS, NowPlayingFrame, NowPlayingText, OpenPlaylist,
    PanelLabels, PanelTab, PinnedStyle, PlayerArt, PlayerSnapshot, PlaylistRow, QueueRow, Repeat,
    THUMB_SLOTS, Target, Toolbar, ToolbarLabels, ToolbarLayout, ToolbarPlayer, ToolbarPositions,
    ToolbarView,
};
use slam_ui::widgets::DropdownView;

slam_testkit::install_counting_allocator!();

const MS: u64 = 1_000_000;

fn specs() -> Vec<RowSpec> {
    let row = |section, kind| RowSpec {
        section,
        kind,
        restart_required: false,
        group: 0,
    };
    vec![
        row(0, RowKind::Toggle { value: true }),
        row(
            1,
            RowKind::Slider {
                min: 0.0,
                max: 100.0,
                step: 1.0,
                value: 30.0,
            },
        ),
        row(
            2,
            RowKind::Dropdown {
                options: 3,
                selected: 1,
            },
        ),
    ]
}

fn labels() -> SettingsLabels {
    let row = |label: &str, options: &[&str]| RowLabels {
        label: label.into(),
        unit: " %".into(),
        options: options.iter().map(|o| (*o).into()).collect(),
        ..RowLabels::default()
    };
    SettingsLabels {
        sections: ["A", "B", "C"].map(String::from).into(),
        rows: vec![
            row("Menu music", &[]),
            row("Volume", &[]),
            row("Cursor", &["Slam", "Classic", "Off"]),
        ],
        ..SettingsLabels::default()
    }
}

#[test]
fn input_and_drawing_do_not_allocate_once_warm() {
    steady_state(ToolbarPlayer::Button);
}

#[test]
fn the_pill_view_does_not_allocate_once_warm() {
    steady_state(ToolbarPlayer::Pill);
}

fn steady_state(player: ToolbarPlayer) {
    let registry = Arc::new(FontRegistry::with_builtin());
    let limits = Limits {
        max_texture_size: 4096,
        max_uniform_block_size: 16384,
        max_uniform_buffer_slots: 12,
        max_texture_slots: 16,
    };
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(limits)).unwrap();
    let theme = Theme {
        pinned_style: slam_ui::toolbar::PinnedStyle::Icons,
        toolbar_player: player,
        ..Theme::default()
    };
    let mut rows = SettingsView::new(Arc::clone(&registry), theme, &specs(), &labels());
    let mut view = ToolbarView::new(
        Arc::clone(&registry),
        theme,
        &ToolbarLabels {
            settings: "Settings".into(),
            home: "Main menu".into(),
            player: "Now playing".into(),
            nothing_playing: "Nothing is playing".into(),
            source_menu: "menu music".into(),
            ..ToolbarLabels::default()
        },
    );
    let white = AtlasRegion {
        texture: TextureId(0),
        origin: Origin::new(0, 0),
        size: Extent::new(1, 1),
        uv: UvRect {
            u0: 0.0,
            v0: 0.0,
            u1: 1.0,
            v1: 1.0,
        },
    };
    let (mut shapes, mut text) = (
        ShapeBatch::with_capacity(512),
        SpriteBatch::with_capacity(2048),
    );
    let (width, height) = (1280.0, 720.0);
    // A title too long for the popup wraps; too long for the bar it is cut with a fade.
    let words = NowPlayingText {
        key: 1,
        title: "A very long title that does not fit the popup of the player at all".into(),
        artist: "Some artist".into(),
        widths: [380.0, 70.0],
        subtitle: 0.0,
        look: [0.0, 0.5],
        model: Arc::new(PlayerSnapshot {
            generation: 1,
            shuffle: true,
            repeat: Repeat::One,
            source: Some("A playlist with a long name".into()),
            ..PlayerSnapshot::default()
        }),
    };
    let art = PlayerArt {
        background: Some(white),
        thumbs: [Some(white); THUMB_SLOTS],
    };
    let layout = ToolbarLayout::new(width, height, &theme, 3).with_player_text(words.widths);
    let mut placed = ToolbarPositions::default();
    placed.set(
        Target::Clock,
        Some(ItemPos {
            anchor: Anchor::Centre,
            offset: 120.0,
        }),
    );
    placed.set(
        Target::Home,
        Some(ItemPos {
            anchor: Anchor::Right,
            offset: -200.0,
        }),
    );
    let mut ease = ItemEase::default();
    let mut bar = Toolbar::new();
    bar.set_pins(&[0, 1, 2]);
    let widgets = [0, 1, 2].map(|i| widget_of(specs()[i].kind));
    let mut now = 0_u64;
    let mut frame = |bar: &Toolbar, clock: u16, glyphs: &mut _, now: u64| {
        shapes.clear();
        text.clear();
        let mut shown = bar.frame(true, clock);
        shown.pill_hover = (clock % 5 < 4).then_some((clock % 5) as u8);
        shown.queue_open = clock.is_multiple_of(4);
        // Free places, items on their way, and a drag with the grid's ticks (ADR-0235).
        if clock.is_multiple_of(3) {
            shown.positions = placed;
            shown.item_shift = [4.0; ITEM_COUNT];
            shown.grid = Some(16.0);
            shown.drag =
                (clock.is_multiple_of(6)).then_some((Target::Clock, [0.0, 0.0], [40.0, 10.0]));
        }
        shown.now_playing = NowPlayingFrame {
            available: !clock.is_multiple_of(7),
            paused: clock.is_multiple_of(2),
            position_ms: (now / MS) as f32,
            length_ms: 90_000.0,
            beat: clock.is_multiple_of(3).then_some(0.5),
            stars: clock.is_multiple_of(5).then_some(4.2),
        };
        view.push(
            &mut shapes,
            &mut text,
            glyphs,
            &mut rows,
            &shown,
            &words,
            &art,
            width,
            height,
            now,
            white,
        )
    };
    // Warm: every clock digit, every tooltip and every popup, open list included.
    for clock in 0..24 * 60 {
        frame(&bar, clock, &mut glyphs, now);
        now += MS;
    }
    for (pin, widget) in widgets.iter().enumerate() {
        let [x, y] = layout.pins()[pin].centre();
        bar.pointer(x, y, &layout);
        frame(&bar, 61, &mut glyphs, now);
        bar.show_popup(pin, *widget, now);
        frame(&bar, 61, &mut glyphs, now + 50 * MS);
        let [x, y] = layout.row(pin, 0.0).widget(0).centre();
        bar.press(x, y, &layout);
        frame(&bar, 61, &mut glyphs, now + 300 * MS);
        // The popup motion is 280 ms: a list that opened is drawn only after it.
        for step in 1..=12 {
            frame(&bar, 61, &mut glyphs, now + (300 + step * 40) * MS);
        }
        bar.close_popup();
        for step in 1..=10 {
            frame(&bar, 61, &mut glyphs, now + (800 + step * 40) * MS);
        }
    }
    // The player's popup, with and without a track, a hovered button, a drag.
    bar.show_player(now);
    for clock in [61, 62, 63, 14] {
        frame(&bar, clock, &mut glyphs, now + 400 * MS);
    }
    let rects = layout.player_rects(0.0);
    let [x, y] = rects.buttons[1].centre();
    bar.pointer(x, y, &layout);
    frame(&bar, 61, &mut glyphs, now + 500 * MS);
    bar.close_player();
    // The popup closes by animation: the frames after it are drawn, then stop being.
    for step in 0..40 {
        frame(&bar, 61, &mut glyphs, now + (520 + step * 10) * MS);
    }
    for target in [layout.settings, layout.home, layout.player] {
        let [x, y] = target.centre();
        bar.pointer(x, y, &layout);
        frame(&bar, 61, &mut glyphs, now);
    }
    // Warm the update side's motion too.
    ease.update(&ToolbarPositions::default(), &layout, now, &theme);
    assert_no_alloc(|| {
        for k in 0..300_u64 {
            let at = now + k * 16 * MS;
            // A drop with the snap, the layout of the new places, and the motion to them.
            let x = layout.bar.x + (k % 50) as f32 * 9.0;
            let positions = layout
                .drop_positions(Target::Clock, x, Some(16.0))
                .unwrap_or_default();
            let moved = layout.with_positions(positions);
            ease.kick(Target::Clock, x, layout.scale);
            let shift = ease.update(&positions, &moved, at, &theme);
            let _ = moved.with_item_shift(shift).target_at(x, 10.0);
            let pin = (k / 20 % 3) as usize;
            // Over a pin, then its popup opens, is dragged, and goes.
            let [x, y] = layout.pins()[pin].centre();
            bar.pointer(x, y, &layout);
            if k % 20 == 2 {
                bar.show_popup(pin, widgets[pin], at);
            }
            if k % 20 == 5 {
                let widget = layout.row(pin, 0.0).widget(0);
                let (x, y) = (
                    widget.x + widget.width * 0.3,
                    widget.y + widget.height / 2.0,
                );
                bar.press(x, y, &layout);
                bar.pointer(x + 20.0, y, &layout);
                bar.release(&layout);
            }
            if k % 20 == 15 {
                bar.back(&layout);
                bar.back(&layout);
            }
            // The player's popup opens, is dragged along its bar, pressed and closed.
            if k % 20 == 16 {
                bar.show_player(at);
                let rects = layout.player_rects(0.0);
                let y = rects.bar.y + rects.bar.height / 2.0;
                bar.press(rects.bar.x + 30.0, y, &layout);
                bar.pointer(rects.bar.x + 90.0, y, &layout);
                bar.release(&layout);
                let [bx, by] = rects.buttons[(k % 6) as usize].centre();
                bar.pointer(bx, by, &layout);
                bar.press(bx, by, &layout);
            }
            // The pill's own buttons, and the chip's click.
            if k % 20 == 10 {
                let target = if layout.is_pill() {
                    layout.pill_parts().buttons[(k / 20 % 4) as usize]
                } else {
                    layout.player
                };
                let [px, py] = target.centre();
                bar.pointer(px, py, &layout);
                bar.press(px, py, &layout);
                bar.release(&layout);
            }
            if k % 20 == 19 {
                bar.back(&layout);
            }
            frame(&bar, (k * 13 % 1440) as u16, &mut glyphs, at);
        }
    });

    // Skin and device lists arrive separately from the settings view. The first chip frame
    // after changing to a long name may not allocate, even if it has drawn only a short one.
    let mut external_list = DropdownView::new(
        Arc::clone(&registry),
        theme,
        &[
            "SLAM",
            "Classic",
            "Очень длинное название скина для проверки плашки на верхней панели",
        ],
    );
    assert!(rows.swap_dropdown(2, &mut external_list));
    let pins = std::array::from_fn::<_, MAX_PINS, _>(|pin| widgets.get(pin).copied());
    let long_value = widget_of(RowKind::Dropdown {
        options: 3,
        selected: 2,
    });
    for pinned_style in [PinnedStyle::Chips, PinnedStyle::Menu, PinnedStyle::Slider] {
        let theme = Theme {
            pinned_style,
            ..theme
        };
        let mut view = ToolbarView::new(
            Arc::clone(&registry),
            theme,
            &ToolbarLabels {
                pinned: "Pinned settings".into(),
                value_on: "On".into(),
                value_off: "Off".into(),
                ..ToolbarLabels::default()
            },
        );
        let mut shown = bar.frame(true, 61);
        shown.pin_widgets = pins;
        shown.pin_menu_since_ns = (pinned_style == PinnedStyle::Menu).then_some(0);
        shown.slider_pins[1] = pinned_style == PinnedStyle::Slider;
        let mut badge = slam_ui::toolbar::NotificationBadge::default();
        let mut push = |count, now, long_name| {
            shapes.clear();
            text.clear();
            shown.unread_notifications = count;
            badge.note_arrival();
            shown.notification_badge = Some(badge.update(count, now, &theme));
            shown.pin_widgets[2] = Some(if long_name { long_value } else { widgets[2] });
            view.push(
                &mut shapes,
                &mut text,
                &mut glyphs,
                &mut rows,
                &shown,
                &words,
                &PlayerArt::default(),
                width,
                height,
                now,
                white,
            );
        };
        // The popups open over 280 ms of frames: warm them open.
        for count in 0..=100 {
            push(count, now + u64::from(count) * 8 * MS, false);
        }
        assert_no_alloc(|| {
            for count in (0..100).rev() {
                push(count, now + u64::from(count) * MS, count % 2 == 1);
            }
        });
    }
}

#[test]
fn the_queue_panel_does_not_allocate_once_warm() {
    panel_steady_state(ToolbarPlayer::Button);
}

#[test]
fn the_pills_queue_panel_does_not_allocate_once_warm() {
    panel_steady_state(ToolbarPlayer::Pill);
}

/// The queue and playlists panel open: hover, scroll, tabs, a drag, a hold, a rename, the
/// source list and a row that leaves, drawn every frame.
fn panel_steady_state(player: ToolbarPlayer) {
    let registry = Arc::new(FontRegistry::with_builtin());
    let limits = Limits {
        max_texture_size: 4096,
        max_uniform_block_size: 16384,
        max_uniform_buffer_slots: 12,
        max_texture_slots: 16,
    };
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(limits)).unwrap();
    let theme = Theme {
        pinned_style: PinnedStyle::Icons,
        toolbar_player: player,
        ..Theme::default()
    };
    let mut rows = SettingsView::new(Arc::clone(&registry), theme, &specs(), &labels());
    let panel_labels = PanelLabels {
        tab_queue: "Queue".into(),
        tab_playlists: "Playlists".into(),
        now_playing: "Now playing".into(),
        up_next: "Up next".into(),
        shuffle: "Shuffle".into(),
        clear: "Clear".into(),
        add_library: "+ Add from library".into(),
        save_playlist: "Save as playlist".into(),
        new_playlist: "New playlist".into(),
        new_playlist_hint: "from the queue or the library".into(),
        menu_music_plays: "Menu music plays".into(),
        source_library: "Library".into(),
        queue_empty: "Nothing is queued".into(),
        back: "Back".into(),
        play: "Play".into(),
        rename_tip: "Rename".into(),
        delete_tip: "Delete".into(),
        add_to_playlist: "Add to playlist".into(),
        delete_playlist: "Delete playlist".into(),
        add_selected_map: "+ Add selected map".into(),
        detail_empty: "No songs yet".into(),
    };
    let mut view = ToolbarView::new(
        Arc::clone(&registry),
        theme,
        &ToolbarLabels {
            nothing_playing: "Nothing is playing".into(),
            source_menu: "menu music".into(),
            panel: panel_labels,
            ..ToolbarLabels::default()
        },
    );
    let white = AtlasRegion {
        texture: TextureId(0),
        origin: Origin::new(0, 0),
        size: Extent::new(1, 1),
        uv: UvRect {
            u0: 0.0,
            v0: 0.0,
            u1: 1.0,
            v1: 1.0,
        },
    };
    let (mut shapes, mut text) = (
        ShapeBatch::with_capacity(4096),
        SpriteBatch::with_capacity(4096),
    );
    let (width, height) = (1280.0, 720.0);
    let queue = |n: usize| -> Vec<QueueRow> {
        (0..n)
            .map(|i| QueueRow {
                title: format!("Queued title number {i} that is rather long").into(),
                artist: format!("Artist {i}").into(),
                // Some rows wrap to two or three lines (ADR-0233).
                widths: [if i % 3 == 0 { 700.0 } else { 120.0 }, 60.0],
                length_ms: if i % 2 == 0 { 0 } else { 93_000 },
                set: i as u32,
                in_playlists: u64::from(i % 2 == 0),
            })
            .collect()
    };
    let playlists: Vec<PlaylistRow> = (0..6)
        .map(|i| PlaylistRow {
            name: format!("Playlist {i}").into(),
            name_width: if i % 2 == 0 { 500.0 } else { 90.0 },
            count: 4,
            minutes: 0,
            detail: format!("{i} songs").into(),
            sets: [1, 2, 3, 4],
            sets_known: 4,
        })
        .collect();
    let model = |generation: u64, rows: usize| {
        Arc::new(PlayerSnapshot {
            generation,
            shuffle: true,
            repeat: Repeat::All,
            source: Some("Playlist 1".into()),
            queue: queue(rows),
            playlists: playlists.clone(),
            open: Some(OpenPlaylist {
                index: 1,
                tracks: queue(rows + 2),
            }),
            playing_in: 1,
            selected_in: 2,
            playing: true,
        })
    };
    let mut words = NowPlayingText {
        key: 1,
        title: "A title".into(),
        artist: "An artist".into(),
        widths: [60.0, 60.0],
        subtitle: 0.0,
        look: [0.0, 0.5],
        model: model(1, 14),
    };
    let art = PlayerArt {
        background: Some(white),
        thumbs: [Some(white); THUMB_SLOTS],
    };
    let layout = ToolbarLayout::new(width, height, &theme, 1).with_player_text(words.widths);
    let mut bar = Toolbar::new();
    bar.set_pins(&[0]);
    bar.show_player(0);
    let queue_button = if layout.is_pill() {
        layout.pill_parts().buttons[3]
    } else {
        layout.player_rects(0.0).buttons[5]
    };
    let [qx, qy] = queue_button.centre();
    bar.press(qx, qy, &layout);
    bar.release(&layout);
    bar.sync_player(&words.model, false);
    let mut frame = |bar: &Toolbar, words: &NowPlayingText, glyphs: &mut _, now: u64| {
        shapes.clear();
        text.clear();
        let mut shown = bar.frame(true, 61);
        shown.now_playing = NowPlayingFrame {
            available: true,
            paused: false,
            position_ms: 1_000.0,
            length_ms: 90_000.0,
            beat: None,
            stars: None,
        };
        view.push(
            &mut shapes,
            &mut text,
            glyphs,
            &mut rows,
            &shown,
            words,
            &art,
            width,
            height,
            now,
            white,
        )
    };
    let geom = |bar: &Toolbar, model: &PlayerSnapshot| {
        layout.panel_geom_for(&bar.frame(true, 0).player.unwrap().panel.shape(), model)
    };
    // Rows of a model as tall as their texts make them (ADR-0233).
    let row_of = |g: &slam_ui::toolbar::PanelGeom, model: &PlayerSnapshot, i: usize| {
        g.row_in(&g.sizes(model), i, 0.0)
    };
    // Escape for the rename or the source list, not for the popup.
    let cancel = |bar: &mut Toolbar| {
        for _ in 0..4 {
            let panel = bar.frame(true, 0).player.map(|p| p.panel);
            let busy =
                panel.is_some_and(|p| p.source_open || p.detail.is_some() || p.menu.is_some());
            if busy || bar.is_renaming() {
                bar.back(&layout);
            }
        }
    };
    // A press on a playlist's row opens its card; the loops that are not about it leave.
    let close_card = |bar: &mut Toolbar| {
        for _ in 0..3 {
            if bar
                .frame(true, 0)
                .player
                .is_some_and(|p| p.panel.detail.is_some())
            {
                bar.back(&layout);
            }
        }
    };
    let mut now = 0_u64;
    let tab_rect = |bar: &Toolbar, tab: PanelTab| {
        geom(bar, &PlayerSnapshot::default()).tabs[tab.index()].centre()
    };
    // Warm: both tabs at every scroll position, the parts hovered, a drag, a hold, a
    // rename, the source list, a row removed and the model replaced.
    for tab in [PanelTab::Queue, PanelTab::Playlists, PanelTab::Queue] {
        let [x, y] = tab_rect(&bar, tab);
        bar.press(x, y, &layout);
        bar.release(&layout);
        for step in 0..12 {
            for _ in 0..8 {
                frame(&bar, &words, &mut glyphs, now);
                now += 16 * MS;
            }
            let [lx, ly] = geom(&bar, &words.model).list.centre();
            bar.scroll(1.0, lx, ly, &layout);
            bar.tick(now, &layout);
            let g = geom(&bar, &words.model);
            let [hx, hy] = row_of(&g, &words.model, step % 4).centre();
            bar.pointer(hx, hy, &layout);
        }
        let g = geom(&bar, &words.model);
        for rect in [
            g.tabs[0], g.tabs[1], g.add, g.save, g.shuffle, g.clear, g.source,
        ] {
            let [x, y] = rect.centre();
            bar.pointer(x, y, &layout);
            for _ in 0..10 {
                frame(&bar, &words, &mut glyphs, now);
                now += 16 * MS;
            }
        }
        bar.scroll(-100.0, 0.0, 0.0, &layout);
    }
    let [lx, ly] = geom(&bar, &words.model).list.centre();
    bar.scroll(-100.0, lx, ly, &layout);
    // The playlists: a hold, a rename, the source list.
    let [x, y] = tab_rect(&bar, PanelTab::Playlists);
    bar.press(x, y, &layout);
    bar.release(&layout);
    bar.scroll(-100.0, lx, ly, &layout);
    let g = geom(&bar, &words.model);
    let parts = g.playlist_row(row_of(&g, &words.model, 1), false);
    let [dx, dy] = parts.delete.centre();
    bar.pointer(dx, dy, &layout);
    bar.press(dx, dy, &layout);
    for _ in 0..20 {
        now += 16 * MS;
        bar.tick(now, &layout);
        frame(&bar, &words, &mut glyphs, now);
    }
    bar.release(&layout);
    let [rx, ry] = parts.rename.centre();
    bar.press(rx, ry, &layout);
    bar.release(&layout);
    bar.sync_player(&words.model, false);
    for _ in 0..10 {
        now += 16 * MS;
        frame(&bar, &words, &mut glyphs, now);
    }
    cancel(&mut bar);
    let [sx, sy] = geom(&bar, &words.model).source.centre();
    bar.press(sx, sy, &layout);
    for _ in 0..20 {
        now += 16 * MS;
        frame(&bar, &words, &mut glyphs, now);
    }
    cancel(&mut bar);
    // The queue: a drag, and a removal that changes the model.
    let [x, y] = tab_rect(&bar, PanelTab::Queue);
    bar.press(x, y, &layout);
    bar.release(&layout);
    let g = geom(&bar, &words.model);
    let [hx, hy] = g.queue_row(row_of(&g, &words.model, 1)).handle.centre();
    bar.press(hx, hy, &layout);
    for k in 0..30 {
        bar.pointer(hx, hy + k as f32 * 4.0, &layout);
        now += 16 * MS;
        frame(&bar, &words, &mut glyphs, now);
    }
    bar.release(&layout);
    let [cx, cy] = g.queue_row(row_of(&g, &words.model, 2)).close.centre();
    bar.press(cx, cy, &layout);
    bar.release(&layout);
    words.model = model(2, 13);
    bar.sync_player(&words.model, false);
    for _ in 0..30 {
        now += 16 * MS;
        bar.tick(now, &layout);
        frame(&bar, &words, &mut glyphs, now);
    }
    let long_model = model(3, 14);
    words.model = Arc::clone(&long_model);
    bar.sync_player(&words.model, false);
    for _ in 0..30 {
        now += 16 * MS;
        frame(&bar, &words, &mut glyphs, now);
    }
    // One more pass of the tabs, so that every layout is warm after the model changes.
    for tab in [PanelTab::Playlists, PanelTab::Queue] {
        let [x, y] = tab_rect(&bar, tab);
        bar.press(x, y, &layout);
        bar.release(&layout);
        for step in 0..14 {
            let [lx, ly] = geom(&bar, &words.model).list.centre();
            bar.scroll(1.0, lx, ly, &layout);
            // Long enough for the scroll to settle: every row that comes into view (and so
            // is laid out, once) has been drawn.
            for _ in 0..40 {
                now += 16 * MS;
                frame(&bar, &words, &mut glyphs, now);
            }
            let _ = step;
        }
        bar.scroll(-100.0, lx, ly, &layout);
        for _ in 0..30 {
            now += 16 * MS;
            frame(&bar, &words, &mut glyphs, now);
        }
    }
    // Every playlist renamed once, so that every name's field is warm wherever the wheel
    // later leaves the list.
    let [x, y] = tab_rect(&bar, PanelTab::Playlists);
    bar.press(x, y, &layout);
    bar.release(&layout);
    for row in 0..14_usize {
        let [lx, ly] = geom(&bar, &words.model).list.centre();
        bar.scroll(-100.0, lx, ly, &layout);
        bar.scroll(row as f32, lx, ly, &layout);
        for _ in 0..40 {
            now += 16 * MS;
            bar.tick(now, &layout);
            frame(&bar, &words, &mut glyphs, now);
        }
        let g = geom(&bar, &words.model);
        let shown = bar.frame(true, 0).player.unwrap().panel.shown[1];
        let rect = g.playlist_row(g.row_in(&g.sizes(&words.model), row, shown), false);
        let [rx, ry] = rect.rename.centre();
        bar.press(rx, ry, &layout);
        bar.release(&layout);
        bar.sync_player(&words.model, false);
        for _ in 0..10 {
            now += 16 * MS;
            frame(&bar, &words, &mut glyphs, now);
        }
        cancel(&mut bar);
    }
    let [lx, ly] = geom(&bar, &words.model).list.centre();
    bar.scroll(-100.0, lx, ly, &layout);
    assert_no_alloc(|| {
        for k in 0..400_u64 {
            now += 16 * MS;
            let tab = if k / 100 % 2 == 0 {
                PanelTab::Queue
            } else {
                PanelTab::Playlists
            };
            if k % 100 == 0 {
                let [x, y] = tab_rect(&bar, tab);
                bar.press(x, y, &layout);
                bar.release(&layout);
            }
            let g = geom(&bar, &words.model);
            // The pointer wanders over rows, buttons and tabs.
            let rect = match k % 7 {
                0 => row_of(&g, &words.model, (k / 7 % 4) as usize),
                1 => g.tabs[(k / 7 % 2) as usize],
                2 => g.add,
                3 => g.save,
                4 => g.source,
                5 => g.queue_row(row_of(&g, &words.model, 1)).close,
                _ => g.list,
            };
            let [px, py] = rect.centre();
            bar.pointer(px, py, &layout);
            if k % 11 == 0 {
                let [lx, ly] = g.list.centre();
                bar.scroll(if k % 22 == 0 { 1.0 } else { -1.0 }, lx, ly, &layout);
            }
            // A drag of the queue's second row, started and dropped again.
            if tab == PanelTab::Queue && k % 20 == 3 {
                let [hx, hy] = g.queue_row(row_of(&g, &words.model, 1)).handle.centre();
                bar.pointer(hx, hy, &layout);
                bar.press(hx, hy, &layout);
                bar.pointer(hx, hy + 60.0, &layout);
            }
            if k % 20 == 6 {
                bar.release(&layout);
            }
            // A hold on a playlist's delete, let go early.
            if tab == PanelTab::Playlists && k % 20 == 8 {
                let parts = g.playlist_row(row_of(&g, &words.model, 1), false);
                let [dx, dy] = parts.delete.centre();
                bar.pointer(dx, dy, &layout);
                bar.press(dx, dy, &layout);
            }
            if k % 20 == 12 {
                bar.release(&layout);
            }
            // The source list, opened and closed; a rename of the same row and its drop.
            if tab == PanelTab::Playlists && k % 20 == 14 {
                bar.press(g.source.x + 2.0, g.source.y + 2.0, &layout);
            }
            if k % 20 == 16 {
                cancel(&mut bar);
            }
            if tab == PanelTab::Playlists && k % 20 == 17 {
                let parts = g.playlist_row(row_of(&g, &words.model, 1), false);
                let [rx, ry] = parts.rename.centre();
                bar.press(rx, ry, &layout);
                bar.release(&layout);
                bar.sync_player(&words.model, false);
            }
            if k % 20 == 18 {
                cancel(&mut bar);
            }
            close_card(&mut bar);
            bar.tick(now, &layout);
            frame(&bar, &words, &mut glyphs, now);
        }
    });

    // A longer queue arrives (the frame that takes it in may allocate) and is scrolled to
    // its end without a warm-up: rows never seen before cost no allocation.
    words.model = model(50, 40);
    bar.sync_player(&words.model, false);
    let [x, y] = tab_rect(&bar, PanelTab::Queue);
    bar.press(x, y, &layout);
    bar.release(&layout);
    let [lx, ly] = geom(&bar, &words.model).list.centre();
    bar.scroll(-100.0, lx, ly, &layout);
    for _ in 0..30 {
        now += 16 * MS;
        bar.tick(now, &layout);
        frame(&bar, &words, &mut glyphs, now);
    }
    assert_no_alloc(|| {
        for k in 0..600_u64 {
            now += 16 * MS;
            if k % 15 == 0 {
                let [lx, ly] = geom(&bar, &words.model).list.centre();
                bar.scroll(if k < 450 { 1.0 } else { -1.0 }, lx, ly, &layout);
            }
            bar.tick(now, &layout);
            frame(&bar, &words, &mut glyphs, now);
        }
    });

    // ADR-0234: the playlist card, the add menu and the list animations.
    let small = model(5, 4);
    let big = model(5, 5);
    words.model = Arc::clone(&small);
    cancel(&mut bar);
    bar.sync_player(&words.model, true);
    let open_card = |bar: &mut Toolbar, model: &PlayerSnapshot| {
        let g = geom(bar, model);
        let parts = g.playlist_row(row_of(&g, model, 1), false);
        let [x, y] = parts.collage.centre();
        bar.pointer(x, y, &layout);
        bar.press(x, y, &layout);
        bar.release(&layout);
    };
    let tab_to = |bar: &mut Toolbar, tab: PanelTab| {
        let [x, y] = tab_rect(bar, tab);
        bar.press(x, y, &layout);
        bar.release(&layout);
    };
    // Warm: the card over every row and scroll position, its header, a rename, a drag, a
    // hold, a track out and one in, and the menu from every place.
    let to_top = |bar: &mut Toolbar, now: &mut u64| {
        let [lx, ly] = geom(bar, &PlayerSnapshot::default()).list.centre();
        bar.scroll(-100.0, lx, ly, &layout);
        for _ in 0..30 {
            *now += 16 * MS;
            bar.tick(*now, &layout);
        }
    };
    tab_to(&mut bar, PanelTab::Playlists);
    to_top(&mut bar, &mut now);
    for round in 0..2 {
        open_card(&mut bar, &words.model);
        bar.sync_player(&words.model, true);
        for _ in 0..30 {
            now += 16 * MS;
            bar.tick(now, &layout);
            frame(&bar, &words, &mut glyphs, now);
        }
        for step in 0..9 {
            let g = geom(&bar, &words.model);
            let [lx, ly] = g.list.centre();
            bar.scroll(if step < 5 { 1.0 } else { -1.0 }, lx, ly, &layout);
            for _ in 0..40 {
                now += 16 * MS;
                bar.tick(now, &layout);
                frame(&bar, &words, &mut glyphs, now);
            }
        }
        let g = geom(&bar, &words.model);
        for rect in [
            g.back,
            g.head_rename,
            g.head_play,
            g.foot_delete,
            g.foot_add,
        ] {
            let [x, y] = rect.centre();
            bar.pointer(x, y, &layout);
            for _ in 0..40 {
                now += 16 * MS;
                bar.tick(now, &layout);
                frame(&bar, &words, &mut glyphs, now);
            }
        }
        let [rx, ry] = g.head_rename.centre();
        bar.press(rx, ry, &layout);
        bar.release(&layout);
        for _ in 0..10 {
            now += 16 * MS;
            frame(&bar, &words, &mut glyphs, now);
        }
        bar.back(&layout);
        let sizes = g.sizes(&words.model);
        let [hx, hy] = g.detail_row(g.row_in(&sizes, 1, 0.0)).handle.centre();
        bar.pointer(hx, hy, &layout);
        bar.press(hx, hy, &layout);
        for k in 0..20 {
            bar.pointer(hx, hy + 4.0 * k as f32, &layout);
            now += 16 * MS;
            frame(&bar, &words, &mut glyphs, now);
        }
        bar.release(&layout);
        let [dx, dy] = g.foot_delete.centre();
        bar.press(dx, dy, &layout);
        for _ in 0..20 {
            now += 16 * MS;
            bar.tick(now, &layout);
            frame(&bar, &words, &mut glyphs, now);
        }
        bar.release(&layout);
        // A track out (the model loses one) and one in (it comes back).
        let [cx, cy] = g.detail_row(g.row_in(&sizes, 1, 0.0)).close.centre();
        bar.press(cx, cy, &layout);
        bar.release(&layout);
        words.model = Arc::clone(&big);
        bar.sync_player(&words.model, true);
        words.model = Arc::clone(&small);
        bar.sync_player(&words.model, true);
        for _ in 0..40 {
            now += 16 * MS;
            bar.tick(now, &layout);
            frame(&bar, &words, &mut glyphs, now);
        }
        words.model = Arc::clone(&big);
        bar.sync_player(&words.model, true);
        for _ in 0..40 {
            now += 16 * MS;
            bar.tick(now, &layout);
            frame(&bar, &words, &mut glyphs, now);
        }
        words.model = Arc::clone(&small);
        bar.sync_player(&words.model, true);
        // A playlist leaves its list: the ghost row.
        cancel(&mut bar);
        let g = geom(&bar, &words.model);
        let parts = g.playlist_row(row_of(&g, &words.model, 1), true);
        let [x, y] = parts.delete.centre();
        bar.press(x, y, &layout);
        now += 2_000 * MS;
        bar.tick(now, &layout);
        bar.release(&layout);
        words.model = Arc::clone(&big);
        bar.sync_player(&words.model, true);
        for _ in 0..40 {
            now += 16 * MS;
            bar.tick(now, &layout);
            frame(&bar, &words, &mut glyphs, now);
        }
        words.model = Arc::clone(&small);
        bar.sync_player(&words.model, true);
        // The menu, from a queue row, the playing row and the header.
        tab_to(&mut bar, PanelTab::Queue);
        for from in 0..3 {
            let g = geom(&bar, &words.model);
            let rect = match from {
                0 => g.queue_row(row_of(&g, &words.model, 1)).add,
                1 => g.playing_row(true).add,
                _ => layout.header_add(),
            };
            let [x, y] = rect.centre();
            bar.pointer(x, y, &layout);
            for _ in 0..40 {
                now += 16 * MS;
                frame(&bar, &words, &mut glyphs, now);
            }
            bar.press(x, y, &layout);
            bar.release(&layout);
            bar.sync_player(&words.model, true);
            for item in 0..7 {
                let menu = bar.frame(true, 0).player.unwrap().panel.menu;
                let Some(menu) = menu else { break };
                let mg = g.add_menu(&menu.anchor, 7, [width, height]);
                let [mx, my] = mg.item(item, 0).centre();
                bar.pointer(mx, my, &layout);
                for _ in 0..25 {
                    now += 16 * MS;
                    frame(&bar, &words, &mut glyphs, now);
                }
                bar.scroll(1.0, mx, my, &layout);
            }
            cancel(&mut bar);
            for _ in 0..20 {
                now += 16 * MS;
                frame(&bar, &words, &mut glyphs, now);
            }
        }
        // The names the card shows.
        let _ = round;
        tab_to(&mut bar, PanelTab::Playlists);
        to_top(&mut bar, &mut now);
    }
    cancel(&mut bar);
    tab_to(&mut bar, PanelTab::Playlists);
    to_top(&mut bar, &mut now);
    for _ in 0..60 {
        now += 16 * MS;
        bar.tick(now, &layout);
        frame(&bar, &words, &mut glyphs, now);
    }
    assert_no_alloc(|| {
        for k in 0..400_u64 {
            now += 16 * MS;
            let g = geom(&bar, &words.model);
            match k % 100 {
                // The card slides in over the playlists.
                0 => {
                    let parts = g.playlist_row(row_of(&g, &words.model, 1), true);
                    let [x, y] = parts.collage.centre();
                    bar.pointer(x, y, &layout);
                    bar.press(x, y, &layout);
                    bar.release(&layout);
                    bar.sync_player(&words.model, true);
                }
                20 => {
                    let [lx, ly] = g.list.centre();
                    bar.scroll(1.0, lx, ly, &layout);
                }
                // The pointer over the header's parts (tooltips), then over a row.
                25 | 30 | 35 => {
                    let rect = [g.back, g.head_rename, g.head_play][(k / 5 % 3) as usize % 3];
                    let [x, y] = rect.centre();
                    bar.pointer(x, y, &layout);
                }
                40 => {
                    let sizes = g.sizes(&words.model);
                    let [hx, hy] = g.detail_row(g.row_in(&sizes, 1, 0.0)).handle.centre();
                    bar.pointer(hx, hy, &layout);
                    bar.press(hx, hy, &layout);
                    bar.pointer(hx, hy + 50.0, &layout);
                }
                45 => {
                    bar.release(&layout);
                }
                // A hold let go early.
                50 => {
                    let [x, y] = g.foot_delete.centre();
                    bar.pointer(x, y, &layout);
                    bar.press(x, y, &layout);
                }
                54 => {
                    bar.release(&layout);
                }
                // A track comes in and goes out.
                58 => {
                    words.model = Arc::clone(&big);
                    bar.sync_player(&words.model, true);
                }
                75 => {
                    words.model = Arc::clone(&small);
                    bar.sync_player(&words.model, true);
                }
                // Back: the card slides out.
                85 => {
                    bar.back(&layout);
                }
                // The menu from a queue row and its close.
                90 => {
                    let [x, y] = tab_rect(&bar, PanelTab::Queue);
                    bar.press(x, y, &layout);
                    bar.release(&layout);
                    let g = geom(&bar, &words.model);
                    let [x, y] = g.queue_row(row_of(&g, &words.model, 1)).add.centre();
                    bar.pointer(x, y, &layout);
                    bar.press(x, y, &layout);
                    bar.release(&layout);
                }
                95 => {
                    bar.back(&layout);
                    let [x, y] = tab_rect(&bar, PanelTab::Playlists);
                    bar.press(x, y, &layout);
                    bar.release(&layout);
                }
                _ => {}
            }
            bar.tick(now, &layout);
            frame(&bar, &words, &mut glyphs, now);
        }
    });
}
