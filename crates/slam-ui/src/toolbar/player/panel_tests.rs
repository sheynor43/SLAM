use std::sync::Arc;

use super::panel_geom::design;
use super::*;
use crate::theme::Theme;
use crate::toolbar::{PinnedStyle, ToolbarPlayer};
use crate::widgets::{EditKey, Move};

fn theme(player: ToolbarPlayer) -> Theme {
    Theme {
        pinned_style: PinnedStyle::Icons,
        toolbar_player: player,
        ..Theme::default()
    }
}

fn layout_of(player: ToolbarPlayer, w: f32, h: f32) -> ToolbarLayout {
    ToolbarLayout::new(w, h, &theme(player), 1).with_player_text([110.0, 60.0])
}

/// Hands the toolbar `model` as the application does: shared.
fn sync(bar: &mut Toolbar, model: &PlayerSnapshot, on_song_select: bool) {
    bar.sync_player(&Arc::new(model.clone()), on_song_select);
}

fn model(queue: usize, playlists: usize) -> PlayerSnapshot {
    PlayerSnapshot {
        generation: 1,
        queue: (0..queue)
            .map(|i| QueueRow {
                title: format!("Title {i}").into(),
                artist: "Artist".into(),
                widths: [0.0; 2],
                length_ms: 0,
                set: i as u32,
                in_playlists: 0,
            })
            .collect(),
        playlists: (0..playlists)
            .map(|i| PlaylistRow {
                name: format!("List {i}").into(),
                count: 3,
                detail: "3 songs".into(),
                ..PlaylistRow::default()
            })
            .collect(),
        ..PlayerSnapshot::default()
    }
}

/// A toolbar with the player open and the queue button pressed, in `player`'s view.
fn open_panel(
    player: ToolbarPlayer,
    size: (f32, f32),
    queue: usize,
    playlists: usize,
) -> (Toolbar, ToolbarLayout, PlayerSnapshot) {
    let layout = layout_of(player, size.0, size.1);
    let model = model(queue, playlists);
    let mut bar = Toolbar::new();
    bar.set_pins(&[1]);
    bar.show_player(0);
    let button = if layout.is_pill() {
        layout.pill_parts().buttons[3]
    } else {
        layout.player_rects(0.0).buttons[button::QUEUE as usize]
    };
    let [x, y] = button.centre();
    bar.press(x, y, &layout);
    bar.release(&layout);
    sync(&mut bar, &model, false);
    assert!(bar.panel_open());
    (bar, layout, model)
}

fn state(bar: &Toolbar) -> PanelFrame {
    bar.frame(true, 0).player.expect("popup open").panel
}

fn geom(bar: &Toolbar, layout: &ToolbarLayout) -> PanelGeom {
    layout.panel_geom(&state(bar).shape())
}

fn click(bar: &mut Toolbar, layout: &ToolbarLayout, rect: &Rect) -> Option<ToolbarEvent> {
    let [x, y] = rect.centre();
    bar.pointer(x, y, layout);
    let event = bar.press(x, y, layout);
    let released = bar.release(layout);
    event.or(released)
}

fn to_tab(bar: &mut Toolbar, layout: &ToolbarLayout, tab: PanelTab) {
    let g = geom(bar, layout);
    click(bar, layout, &g.tabs[tab.index()]);
    assert_eq!(state(bar).tab, tab);
}

fn inside(outer: &Rect, inner: &Rect) -> bool {
    inner.x >= outer.x - 0.5
        && inner.y >= outer.y - 0.5
        && inner.x + inner.width <= outer.x + outer.width + 0.5
        && inner.y + inner.height <= outer.y + outer.height + 0.5
}

fn apart(a: &Rect, b: &Rect) -> bool {
    a.x + a.width <= b.x + 0.5
        || b.x + b.width <= a.x + 0.5
        || a.y + a.height <= b.y + 0.5
        || b.y + b.height <= a.y + 0.5
}

#[test]
fn the_panel_fits_the_window_in_both_views_sizes_and_tabs() {
    for player in [ToolbarPlayer::Button, ToolbarPlayer::Pill] {
        for size in [(1280.0, 720.0), (1920.0, 1080.0)] {
            for (queue, playlists) in [(0, 0), (3, 2), (60, 40)] {
                let (mut bar, layout, _) = open_panel(player, size, queue, playlists);
                for tab in [PanelTab::Queue, PanelTab::Playlists] {
                    to_tab(&mut bar, &layout, tab);
                    let g = geom(&bar, &layout);
                    let window = Rect {
                        x: 0.0,
                        y: 0.0,
                        width: size.0,
                        height: size.1,
                    };
                    assert!(
                        inside(&window, &g.plate),
                        "{player:?} {size:?} {tab:?} plate"
                    );
                    assert!(inside(&g.plate, &g.list), "list in plate");
                    assert!(g.visible >= 1 && g.visible <= design::QUEUE_ROWS);
                    assert!(inside(&g.plate, &g.tab_bar));
                    match tab {
                        PanelTab::Queue => {
                            assert!(inside(&g.plate, &g.add) && inside(&g.plate, &g.save));
                            assert!(apart(&g.add, &g.save));
                            assert!(apart(&g.shuffle, &g.clear));
                            assert!(g.up_head.y + g.up_head.height <= g.list.y + 0.5);
                        }
                        PanelTab::Playlists => {
                            assert!(inside(&g.plate, &g.source));
                            assert!(apart(&g.source_label, &g.source));
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn the_panel_is_the_lower_part_of_the_window_under_the_card_or_the_pills_popup() {
    for player in [ToolbarPlayer::Button, ToolbarPlayer::Pill] {
        for size in [(1280.0, 720.0), (360.0, 720.0)] {
            let (bar, layout, _) = open_panel(player, size, 3, 1);
            let g = geom(&bar, &layout);
            let popup = layout.player_rects(0.0).popup;
            // Below the card's top half, as wide as it and on its edges: one window.
            assert!(g.plate.y >= popup.y + popup.height * 0.5, "{player:?}");
            assert!(
                g.plate.y <= popup.y + popup.height,
                "overlaps the card's foot"
            );
            assert!((g.plate.x - popup.x).abs() < 0.5, "{player:?} {size:?}");
            assert!((g.plate.width - popup.width).abs() < 0.5);
        }
    }
}

#[test]
fn queue_buttons_ask_for_their_actions() {
    let (mut bar, layout, _) = open_panel(ToolbarPlayer::Button, (1280.0, 720.0), 4, 0);
    let g = geom(&bar, &layout);
    let player = |a| Some(ToolbarEvent::Player(a));
    assert_eq!(
        click(&mut bar, &layout, &g.shuffle),
        player(PlayerAction::QueueShuffle)
    );
    assert_eq!(
        click(&mut bar, &layout, &g.clear),
        player(PlayerAction::QueueClear)
    );
    assert_eq!(
        click(&mut bar, &layout, &g.add),
        player(PlayerAction::AddFromLibrary)
    );
    assert_eq!(
        click(&mut bar, &layout, &g.save),
        player(PlayerAction::SaveAsPlaylist)
    );
    let row = g.queue_row(g.row(2, 0.0));
    assert_eq!(
        click(&mut bar, &layout, &row.close),
        player(PlayerAction::QueueRemove(2))
    );
    assert_eq!(state(&bar).removed.map(|r| r.row), Some(2));
    // Pressing the row itself does nothing but keep the popup.
    assert_eq!(
        click(&mut bar, &layout, &g.row(1, 0.0)),
        Some(ToolbarEvent::Absorbed)
    );
    assert!(bar.player_open());
}

#[test]
fn the_tabs_switch_and_the_padding_does_not_close_the_popup() {
    let (mut bar, layout, _) = open_panel(ToolbarPlayer::Button, (1280.0, 720.0), 2, 1);
    to_tab(&mut bar, &layout, PanelTab::Playlists);
    to_tab(&mut bar, &layout, PanelTab::Queue);
    let g = geom(&bar, &layout);
    let [x, y] = [g.plate.x + 2.0, g.plate.y + g.plate.height - 2.0];
    assert_eq!(bar.press(x, y, &layout), Some(ToolbarEvent::Absorbed));
    assert!(bar.player_open());
    // Outside both the card and the panel closes it.
    assert_eq!(
        bar.press(5.0, 700.0, &layout),
        Some(ToolbarEvent::ClosePlayer)
    );
}

fn drag(
    bar: &mut Toolbar,
    layout: &ToolbarLayout,
    from: usize,
    to_row: usize,
) -> Option<ToolbarEvent> {
    let g = geom(bar, layout);
    let scroll = state(bar).scroll[0];
    let [hx, hy] = g.queue_row(g.row(from, scroll)).handle.centre();
    bar.pointer(hx, hy, layout);
    assert_eq!(bar.press(hx, hy, layout), Some(ToolbarEvent::Absorbed));
    assert_eq!(state(bar).drag.map(|d| usize::from(d.from)), Some(from));
    let target = g.row(to_row, scroll);
    let y = target.y + target.height / 2.0 + (hy - g.row(from, scroll).y - target.height / 2.0);
    bar.pointer(hx, y, layout);
    bar.release(layout)
}

#[test]
fn dragging_a_row_by_its_handle_moves_it_either_way() {
    let (mut bar, layout, _) = open_panel(ToolbarPlayer::Button, (1280.0, 720.0), 6, 0);
    assert_eq!(
        drag(&mut bar, &layout, 1, 4),
        Some(ToolbarEvent::Player(PlayerAction::QueueMove {
            from: 1,
            to: 4
        }))
    );
    assert_eq!(
        drag(&mut bar, &layout, 5, 0),
        Some(ToolbarEvent::Player(PlayerAction::QueueMove {
            from: 5,
            to: 0
        }))
    );
    assert_eq!(drag(&mut bar, &layout, 3, 3), None, "dropped where it was");
    assert!(state(&bar).drag.is_none());
    // The slot a drag in progress would take is known to the view.
    let g = geom(&bar, &layout);
    let [hx, hy] = g.queue_row(g.row(2, 0.0)).handle.centre();
    bar.press(hx, hy, &layout);
    let below = g.row(4, 0.0);
    bar.pointer(
        hx,
        below.y + below.height / 2.0 + (hy - g.row(2, 0.0).y - below.height / 2.0),
        &layout,
    );
    assert_eq!(bar.drag_slot(&layout), Some((2, 4)));
}

#[test]
fn a_drag_at_the_lists_edge_scrolls_it() {
    let (mut bar, layout, _) = open_panel(ToolbarPlayer::Button, (1280.0, 720.0), 30, 0);
    let g = geom(&bar, &layout);
    let [hx, hy] = g.queue_row(g.row(1, 0.0)).handle.centre();
    bar.press(hx, hy, &layout);
    bar.pointer(hx, g.list.y + g.list.height - 1.0, &layout);
    let mut now = 1_000_000_000;
    bar.tick(now, &layout);
    for _ in 0..30 {
        now += 16_000_000;
        bar.tick(now, &layout);
    }
    assert!(state(&bar).scroll[0] > 1.0, "scrolled down");
    assert!(state(&bar).scroll[0] <= g.max_scroll(30));
    // Dropping at the bottom edge lands on a row far below the start.
    let event = bar.release(&layout);
    assert!(matches!(
        event,
        Some(ToolbarEvent::Player(PlayerAction::QueueMove { from: 1, to })) if to > 5
    ));
}

#[test]
fn the_wheel_scrolls_inside_the_list_and_clamps() {
    let (mut bar, layout, _) = open_panel(ToolbarPlayer::Button, (1280.0, 720.0), 20, 0);
    let g = geom(&bar, &layout);
    let [x, y] = g.list.centre();
    assert!(bar.scroll(2.0, x, y, &layout));
    assert!((state(&bar).scroll[0] - 2.0).abs() < 1e-4);
    assert!(bar.scroll(500.0, x, y, &layout));
    assert!((state(&bar).scroll[0] - g.max_scroll(20)).abs() < 1e-4);
    assert!(bar.scroll(-500.0, x, y, &layout));
    assert_eq!(state(&bar).scroll[0], 0.0);
    // Over the panel's header it is taken without moving; outside it is not taken.
    assert!(bar.scroll(1.0, g.tab_bar.x + 2.0, g.tab_bar.y + 2.0, &layout));
    assert_eq!(state(&bar).scroll[0], 0.0);
    assert!(!bar.scroll(1.0, 3.0, 700.0, &layout));
}

#[test]
fn the_scroll_follows_a_shrinking_model() {
    let (mut bar, layout, _) = open_panel(ToolbarPlayer::Button, (1280.0, 720.0), 20, 0);
    let g = geom(&bar, &layout);
    let [x, y] = g.list.centre();
    bar.scroll(500.0, x, y, &layout);
    assert!(state(&bar).scroll[0] > 5.0);
    sync(&mut bar, &model(3, 0), false);
    assert!(state(&bar).scroll[0] <= 2.0);
    assert_eq!(
        bar.panel_window(),
        Some((PanelTab::Queue, state(&bar).scroll[0] as usize))
    );
}

#[test]
fn playlist_rows_play_pick_a_source_and_add_the_selection() {
    let (mut bar, layout, mut m) = open_panel(ToolbarPlayer::Button, (1280.0, 720.0), 2, 3);
    to_tab(&mut bar, &layout, PanelTab::Playlists);
    let g = geom(&bar, &layout);
    let parts = g.playlist_row(g.row(1, 0.0), false);
    assert_eq!(
        click(&mut bar, &layout, &parts.play),
        Some(ToolbarEvent::Player(PlayerAction::PlayPlaylist(1)))
    );
    // "+" only on the song select.
    sync(&mut bar, &m, true);
    let g = geom(&bar, &layout);
    let parts = g.playlist_row(g.row(2, 0.0), true);
    assert_eq!(
        click(&mut bar, &layout, &parts.add),
        Some(ToolbarEvent::Player(PlayerAction::PlaylistAddSelected(2)))
    );
    sync(&mut bar, &m, false);
    let g = geom(&bar, &layout);
    let parts = g.playlist_row(g.row(2, 0.0), false);
    assert_ne!(
        click(&mut bar, &layout, &parts.rename),
        Some(ToolbarEvent::Player(PlayerAction::PlaylistAddSelected(2)))
    );
    sync(&mut bar, &m, false);
    assert!(bar.is_renaming());
    bar.back(&layout);
    assert!(!bar.is_renaming() && bar.player_open());
    // The source list: open, pick a playlist, open, pick the library.
    let g = geom(&bar, &layout);
    assert_eq!(
        click(&mut bar, &layout, &g.source),
        Some(ToolbarEvent::Player(PlayerAction::PanelClick))
    );
    assert!(state(&bar).source_open);
    let g = geom(&bar, &layout);
    assert!(g.options.width > 0.0);
    assert_eq!(
        click(&mut bar, &layout, &g.option(2, 0)),
        Some(ToolbarEvent::Player(PlayerAction::SetSource(Some(1))))
    );
    assert!(!state(&bar).source_open);
    let g = geom(&bar, &layout);
    click(&mut bar, &layout, &g.source);
    let g = geom(&bar, &layout);
    assert_eq!(
        click(&mut bar, &layout, &g.option(0, 0)),
        Some(ToolbarEvent::Player(PlayerAction::SetSource(None)))
    );
    // Escape closes an open list before the popup.
    let g = geom(&bar, &layout);
    click(&mut bar, &layout, &g.source);
    assert_eq!(bar.back(&layout), Some(ToolbarEvent::Absorbed));
    assert!(bar.player_open() && !state(&bar).source_open);
    m.generation += 1;
    let _ = m;
}

#[test]
fn a_new_playlist_asks_for_one_and_starts_renaming_it_when_it_exists() {
    let (mut bar, layout, mut m) = open_panel(ToolbarPlayer::Button, (1280.0, 720.0), 0, 2);
    to_tab(&mut bar, &layout, PanelTab::Playlists);
    let g = geom(&bar, &layout);
    assert_eq!(
        click(&mut bar, &layout, &g.row(2, 0.0)),
        Some(ToolbarEvent::Player(PlayerAction::PlaylistCreate))
    );
    assert!(!bar.is_renaming(), "not before the playlist is there");
    m.playlists.push(PlaylistRow {
        name: "Playlist 3".into(),
        ..PlaylistRow::default()
    });
    sync(&mut bar, &m, false);
    assert!(bar.is_renaming());
    let (index, buf) = state(&bar).rename.unwrap();
    assert_eq!(index, 2);
    assert_eq!(buf.as_str(), "Playlist 3");
    assert_eq!(buf.selection().range(), (0, buf.as_str().len()));
}

#[test]
fn renaming_commits_with_enter_or_a_press_elsewhere_and_escape_cancels() {
    use crate::settings_screen::SettingsInput;
    let (mut bar, layout, m) = open_panel(ToolbarPlayer::Button, (1280.0, 720.0), 0, 2);
    to_tab(&mut bar, &layout, PanelTab::Playlists);
    let g = geom(&bar, &layout);
    // The pencil starts it once the model is synced; the name is selected.
    click(
        &mut bar,
        &layout,
        &g.playlist_row(g.row(1, 0.0), false).rename,
    );
    sync(&mut bar, &m, false);
    assert_eq!(state(&bar).rename.map(|r| r.0), Some(1));
    assert!(bar.is_editing());
    for c in "Mix".chars() {
        assert_eq!(
            bar.key(SettingsInput::Type(c), &layout),
            Some(ToolbarEvent::Absorbed)
        );
    }
    assert_eq!(
        state(&bar).rename.unwrap().1.as_str(),
        "Mix",
        "typing replaced the selection"
    );
    bar.key(SettingsInput::Erase, &layout);
    bar.key(SettingsInput::Type('!'), &layout);
    assert_eq!(
        bar.key(SettingsInput::Activate, &layout),
        Some(ToolbarEvent::Player(PlayerAction::PlaylistRename(1)))
    );
    assert_eq!(bar.take_rename(), Some((1, "Mi!".to_owned())));
    assert_eq!(bar.take_rename(), None);
    assert!(!bar.is_renaming());
    // Escape drops it with no action, and the popup stays.
    click(
        &mut bar,
        &layout,
        &g.playlist_row(g.row(0, 0.0), false).rename,
    );
    sync(&mut bar, &m, false);
    bar.key(SettingsInput::Type('x'), &layout);
    assert_eq!(bar.back(&layout), Some(ToolbarEvent::Absorbed));
    assert!(!bar.is_renaming() && bar.player_open());
    assert_eq!(bar.take_rename(), None);
    // A press elsewhere commits it; an empty name changes nothing.
    click(
        &mut bar,
        &layout,
        &g.playlist_row(g.row(0, 0.0), false).rename,
    );
    sync(&mut bar, &m, false);
    bar.key(SettingsInput::Type('A'), &layout);
    let event = click(&mut bar, &layout, &g.tab_bar);
    assert_eq!(
        event,
        Some(ToolbarEvent::Player(PlayerAction::PlaylistRename(0)))
    );
    assert_eq!(bar.take_rename(), Some((0, "A".to_owned())));
    click(
        &mut bar,
        &layout,
        &g.playlist_row(g.row(0, 0.0), false).rename,
    );
    sync(&mut bar, &m, false);
    bar.key(SettingsInput::Erase, &layout);
    assert_eq!(
        bar.key(SettingsInput::Activate, &layout),
        Some(ToolbarEvent::Absorbed)
    );
    assert_eq!(bar.take_rename(), None);
}

#[test]
fn a_playlist_is_deleted_only_when_the_hold_fills() {
    let (mut bar, layout, _) = open_panel(ToolbarPlayer::Button, (1280.0, 720.0), 0, 2);
    to_tab(&mut bar, &layout, PanelTab::Playlists);
    let g = geom(&bar, &layout);
    let delete = g.playlist_row(g.row(1, 0.0), false).delete;
    let confirm = Theme::ns(layout.theme.hold_confirm_ms);
    let [x, y] = delete.centre();
    let mut now = 1_000_000_000;
    bar.tick(now, &layout);
    bar.pointer(x, y, &layout);
    assert_eq!(bar.press(x, y, &layout), Some(ToolbarEvent::Absorbed));
    assert!(state(&bar).hold.is_some());
    now += confirm / 2;
    assert_eq!(bar.tick(now, &layout), None, "half way");
    // Let go early: nothing happens, however long it takes after.
    bar.release(&layout);
    now += 2 * confirm;
    assert_eq!(bar.tick(now, &layout), None);
    assert!(state(&bar).hold.is_none());
    // Held to the end it confirms, once.
    bar.pointer(x, y, &layout);
    bar.press(x, y, &layout);
    now += confirm + 1_000_000;
    assert_eq!(
        bar.tick(now, &layout),
        Some(ToolbarEvent::Player(PlayerAction::PlaylistDelete(1)))
    );
    now += confirm;
    assert_eq!(bar.tick(now, &layout), None);
    bar.release(&layout);
    // Moving off the button drops the hold.
    bar.pointer(x, y, &layout);
    bar.press(x, y, &layout);
    bar.pointer(x, y + 200.0, &layout);
    now += 10 * confirm;
    assert_eq!(bar.tick(now, &layout), None);
}

#[test]
fn closing_the_popup_drops_a_drag_and_a_hold() {
    let (mut bar, layout, _) = open_panel(ToolbarPlayer::Button, (1280.0, 720.0), 4, 0);
    let g = geom(&bar, &layout);
    let [hx, hy] = g.queue_row(g.row(1, 0.0)).handle.centre();
    bar.press(hx, hy, &layout);
    assert!(state(&bar).drag.is_some());
    bar.close_player();
    bar.tick(1, &layout);
    assert!(bar.panel.frame.drag.is_none());
}

#[test]
fn the_removed_row_is_remembered_for_its_exit_and_then_forgotten() {
    let (mut bar, layout, _) = open_panel(ToolbarPlayer::Button, (1280.0, 720.0), 4, 0);
    let g = geom(&bar, &layout);
    bar.tick(1_000_000_000, &layout);
    click(&mut bar, &layout, &g.queue_row(g.row(1, 0.0)).close);
    assert_eq!(
        state(&bar).removed,
        Some(Removal {
            list: ListKind::Queue,
            row: 1,
            since_ns: 1_000_000_000
        })
    );
    bar.tick(
        1_000_000_000 + Theme::ns(layout.theme.player_remove_ms) / 2,
        &layout,
    );
    assert!(state(&bar).removed.is_some());
    bar.tick(
        1_000_000_000 + 3 * Theme::ns(layout.theme.player_remove_ms),
        &layout,
    );
    assert!(state(&bar).removed.is_none());
}

#[test]
fn the_edit_buffer_types_erases_and_cuts_on_characters() {
    let mut buf = EditBuf::selected("Warm-up");
    assert_eq!(buf.selection().range(), (0, buf.as_str().len()));
    buf.push('Я');
    assert_eq!(buf.as_str(), "Я");
    buf.push('x');
    buf.push(' ');
    buf.push('y');
    buf.erase(true);
    assert_eq!(buf.as_str(), "Яx ");
    buf.erase(false);
    buf.erase(false);
    assert_eq!(buf.as_str(), "Я");
    buf.erase(false);
    assert!(buf.is_empty());
    assert!(!buf.push('\n'), "control characters are not typed");
    // A long text is cut on a character boundary, and typing stops at the limit.
    let long = "ж".repeat(EDIT_MAX);
    let mut buf = EditBuf::selected(&long);
    assert_eq!(buf.as_str().len(), EDIT_MAX);
    assert!(!buf.push('a') || buf.as_str().len() <= EDIT_MAX);
    let mut full = EditBuf::selected(&"a".repeat(EDIT_MAX));
    full.key(EditKey::Move {
        by: Move::End,
        extend: false,
    });
    assert!(!full.push('b'));
    assert_eq!(full.as_str().len(), EDIT_MAX);
}

#[test]
fn the_name_is_edited_at_the_caret() {
    let mut buf = EditBuf::selected("Моя карта");
    let step = |by, extend| EditKey::Move { by, extend };
    buf.key(step(Move::Home, false));
    buf.push('>');
    assert_eq!(buf.as_str(), ">Моя карта");
    buf.key(step(Move::Right, true));
    buf.key(step(Move::Right, true));
    buf.push('Т');
    assert_eq!(buf.as_str(), ">Тя карта");
    buf.key(EditKey::Delete { word: false });
    assert_eq!(buf.as_str(), ">Т карта");
    buf.key(step(Move::WordRight, false));
    buf.erase(false);
    assert_eq!(buf.as_str(), ">Ткарта");
    buf.key(EditKey::SelectAll);
    buf.erase(false);
    assert!(buf.is_empty());
}

#[test]
fn thumbnail_slots_follow_the_rows_in_view_and_never_exceed_the_budget() {
    assert_eq!(queue_slot(3, 3), Some(1));
    assert_eq!(queue_slot(2, 3), None);
    assert_eq!(queue_slot(3 + QUEUE_ROW_SLOTS, 3), None);
    assert_eq!(
        queue_slot(3 + QUEUE_ROW_SLOTS - 1, 3),
        Some(QUEUE_ROW_SLOTS)
    );
    assert_eq!(playlist_slot(0, 0, 0), Some(1));
    assert_eq!(playlist_slot(1, 3, 0), Some(1 + COLLAGE + 3));
    assert_eq!(playlist_slot(PLAYLIST_ROW_SLOTS, 0, 0), None);
    assert_eq!(playlist_slot(0, COLLAGE, 0), None);
    let last = playlist_slot(PLAYLIST_ROW_SLOTS - 1, COLLAGE - 1, 0).unwrap();
    assert_eq!(last, THUMB_SLOTS - 1);
    const { assert!(QUEUE_ROW_SLOTS < THUMB_SLOTS) };
}

#[test]
fn the_panel_window_names_the_tab_and_first_row_only_while_open() {
    let (mut bar, layout, _) = open_panel(ToolbarPlayer::Button, (1280.0, 720.0), 20, 5);
    assert_eq!(bar.panel_window(), Some((PanelTab::Queue, 0)));
    to_tab(&mut bar, &layout, PanelTab::Playlists);
    assert_eq!(bar.panel_window().map(|w| w.0), Some(PanelTab::Playlists));
    bar.close_player();
    assert_eq!(bar.panel_window(), None);
}

#[test]
fn long_russian_labels_wrap_in_the_footer_buttons_instead_of_being_cut() {
    use crate::i18n::Localizer;
    use crate::menu::view::Typesetter;
    use slam_text::FontRegistry;
    let localizer = Localizer::builtin().unwrap();
    localizer.set_language("ru").unwrap();
    let labels = PanelLabels::from_localizer(&localizer);
    let theme = Theme::default();
    for (width, height) in [(1280.0_f32, 720.0_f32), (1920.0, 1080.0)] {
        let layout = ToolbarLayout::new(width, height, &theme, 1);
        let g = layout.panel_geom(&PanelShape {
            tab: PanelTab::Queue,
            queue: 3,
            playlists: 0,
            add_slot: false,
            source_open: false,
            detail: None,
            extra: 0.0,
        });
        let mut type_setter =
            Typesetter::new(Arc::new(FontRegistry::with_builtin()), theme.font_weight);
        for (text, rect) in [
            (&labels.add_library, g.add),
            (&labels.save_playlist, g.save),
        ] {
            let mut line = crate::menu::view::Line::new(text);
            type_setter.lay_out_wrapped(
                &mut line,
                theme.semibold_face(crate::theme::typography::SM * layout.scale),
                rect.width - 12.0 * layout.scale,
            );
            assert!(
                line.layout.height() <= rect.height,
                "{text:?} fits the button's height at {width}"
            );
        }
    }
}

#[test]
fn keys_while_renaming_are_taken_and_the_screens_do_not_see_the_arrows() {
    use crate::settings_screen::SettingsInput;
    let (mut bar, layout, m) = open_panel(ToolbarPlayer::Button, (1280.0, 720.0), 0, 1);
    to_tab(&mut bar, &layout, PanelTab::Playlists);
    let g = geom(&bar, &layout);
    click(
        &mut bar,
        &layout,
        &g.playlist_row(g.row(0, 0.0), false).rename,
    );
    sync(&mut bar, &m, false);
    assert_eq!(
        bar.key(SettingsInput::Left, &layout),
        Some(ToolbarEvent::Absorbed)
    );
    assert_eq!(
        bar.key(SettingsInput::Up, &layout),
        Some(ToolbarEvent::Absorbed)
    );
}

#[test]
fn hit_tests_read_the_scroll_on_show_while_it_settles() {
    let (mut bar, layout, _) = open_panel(ToolbarPlayer::Button, (1280.0, 720.0), 20, 0);
    let g = geom(&bar, &layout);
    let [x, y] = g.list.centre();
    assert!(bar.scroll(4.0, x, y, &layout));
    assert_eq!(state(&bar).scroll[0], 4.0);
    // Not a frame has passed: the rows are still where they were drawn.
    assert_eq!(state(&bar).shown[0], 0.0);
    let row = g.row(0, 0.0);
    let [rx, ry] = [row.x + row.width / 2.0, row.y + row.height / 2.0];
    bar.pointer(rx, ry, &layout);
    assert_eq!(state(&bar).hover, Some(PanelHit::Row(0)));
    // It settles on the target.
    let mut now = 1_000_000_000;
    for _ in 0..120 {
        now += 16_000_000;
        bar.tick(now, &layout);
    }
    assert!((state(&bar).shown[0] - 4.0).abs() < 0.01);
    bar.pointer(rx, ry, &layout);
    assert_eq!(state(&bar).hover, Some(PanelHit::Row(4)));
}

#[test]
fn a_drag_is_let_go_when_the_queue_changes_under_it() {
    let (mut bar, layout, _) = open_panel(ToolbarPlayer::Button, (1280.0, 720.0), 6, 0);
    let g = geom(&bar, &layout);
    let [hx, hy] = g.queue_row(g.row(2, 0.0)).handle.centre();
    bar.press(hx, hy, &layout);
    assert!(state(&bar).drag.is_some());
    // The same model again (the screen changed): the drag goes on.
    sync(&mut bar, &model(6, 0), true);
    assert!(state(&bar).drag.is_some());
    // A track ended and left the queue: row 2 is another entry now.
    let mut next = model(5, 0);
    next.generation = 2;
    sync(&mut bar, &next, true);
    assert!(state(&bar).drag.is_none());
    assert_eq!(bar.release(&layout), None);
}

#[test]
fn the_source_list_opens_where_the_window_has_room_and_shows_what_fits() {
    let shape = |open| PanelShape {
        tab: PanelTab::Playlists,
        queue: 3,
        playlists: 20,
        add_slot: false,
        source_open: open,
        detail: None,
        extra: 0.0,
    };
    for height in [300.0, 400.0, 560.0, 720.0, 1080.0] {
        let layout = layout_of(ToolbarPlayer::Button, 1280.0, height);
        let g = layout.panel_geom(&shape(true));
        let window = Rect {
            x: 0.0,
            y: 0.0,
            width: 1280.0,
            height,
        };
        assert!(g.options_visible >= 1 && g.options_visible <= design::OPTIONS_SHOWN);
        assert!(apart(&g.options, &g.source), "{height}: covers its button");
        if g.options.y >= 0.0 && g.options.y + g.options.height <= height + 0.5 {
            assert!(inside(&window, &g.options), "{height}");
        }
        // The last visible option is hit, one more is not shown.
        let last = g.options_visible - 1;
        let r = g.option(last, 0);
        let [x, y] = r.centre();
        assert_eq!(g.option_at(x, y, 0, 21), Some(last));
    }
    let tall = layout_of(ToolbarPlayer::Button, 1280.0, 1080.0).panel_geom(&shape(true));
    assert_eq!(tall.options_visible, design::OPTIONS_SHOWN);
    // The list always opens downward and the window grows under it: it never crosses the
    // frame (ADR-0233), in a window with room and in a short one.
    let short = PanelGeom::new(100.0, 40.0, 320.0, &shape(true), 1.0, 330.0);
    assert!(short.options_visible >= 1);
    let high = PanelGeom::new(100.0, 40.0, 320.0, &shape(true), 1.0, 900.0);
    assert_eq!(high.options_visible, design::OPTIONS_SHOWN);
    assert!(high.options.y > high.source.y, "down");
    for g in [short, high, tall] {
        assert!(inside(&g.plate, &g.options), "{g:?}");
    }
    let closed = PanelGeom::new(100.0, 40.0, 320.0, &shape(false), 1.0, 900.0);
    assert!(
        high.plate.height >= closed.plate.height,
        "grows, never shrinks"
    );
    assert!(
        high.plate.y + high.plate.height >= high.options.y + high.options.height,
        "the frame's bottom edge is under the list"
    );
}

/// A queue whose even rows have titles and artists too long for one line (ADR-0233).
fn tall_model(queue: usize) -> PlayerSnapshot {
    let mut model = model(queue, 0);
    for (i, row) in model.queue.iter_mut().enumerate() {
        if i % 2 == 0 {
            row.widths = [4000.0, 3000.0];
        }
    }
    model
}

/// [`open_panel`] over `model`, which the toolbar is handed shared.
fn open_panel_over(
    player: ToolbarPlayer,
    size: (f32, f32),
    model: &PlayerSnapshot,
) -> (Toolbar, ToolbarLayout, Arc<PlayerSnapshot>) {
    let layout = layout_of(player, size.0, size.1);
    let shared = Arc::new(model.clone());
    let mut bar = Toolbar::new();
    bar.set_pins(&[1]);
    bar.show_player(0);
    let button = if layout.is_pill() {
        layout.pill_parts().buttons[3]
    } else {
        layout.player_rects(0.0).buttons[button::QUEUE as usize]
    };
    let [x, y] = button.centre();
    bar.press(x, y, &layout);
    bar.release(&layout);
    bar.sync_player(&shared, false);
    assert!(bar.panel_open());
    (bar, layout, shared)
}

/// The panel's parts for the rows of `model`, and their sizes.
fn tall_geom(bar: &Toolbar, layout: &ToolbarLayout, model: &Arc<PlayerSnapshot>) -> PanelGeom {
    layout.panel_geom_for(&state(bar).shape(), model)
}

#[test]
fn long_texts_wrap_to_more_lines_and_the_rows_grow_in_height() {
    let (bar, layout, model) =
        open_panel_over(ToolbarPlayer::Button, (1280.0, 720.0), &tall_model(6));
    let g = tall_geom(&bar, &layout, &model);
    let sizes = g.sizes(&model);
    for i in 0..6 {
        let [title, artist] = sizes.lines(i);
        if i % 2 == 0 {
            assert!(title >= 2 && artist >= 2, "row {i} wraps: {title} {artist}");
            assert!(sizes.height(i) > g.row_h * 1.3, "row {i} is taller");
        } else {
            assert_eq!([title, artist], [1, 1]);
            assert!((sizes.height(i) - g.row_h).abs() < 1e-3);
        }
    }
    // The rows stand one below the other, whatever their heights.
    for i in 1..6 {
        let (a, b) = (g.row_in(&sizes, i - 1, 0.0), g.row_in(&sizes, i, 0.0));
        assert!(
            (a.y + a.height - b.y).abs() < 1e-3,
            "row {i} follows {}",
            i - 1
        );
    }
    // The list's window grows with them, up to its cap.
    let few = open_panel_over(ToolbarPlayer::Button, (1280.0, 720.0), &tall_model(2));
    let short = open_panel_over(ToolbarPlayer::Button, (1280.0, 720.0), &model_of(2));
    let (tall, base) = (
        tall_geom(&few.0, &few.1, &few.2),
        tall_geom(&short.0, &short.1, &short.2),
    );
    assert!(tall.list.height > base.list.height);
    assert!(g.list.height <= design::QUEUE_ROWS as f32 * g.row_h + 1e-3);
    // The texts never get more lines than the cap.
    assert!(sizes.lines(0)[0] <= design::MAX_LINES);
}

fn model_of(queue: usize) -> Arc<PlayerSnapshot> {
    Arc::new(model(queue, 0))
}

#[test]
fn hits_follow_the_rows_heights_and_the_cross_of_a_tall_row_removes_it() {
    let (mut bar, layout, model) =
        open_panel_over(ToolbarPlayer::Button, (1280.0, 720.0), &tall_model(6));
    let g = tall_geom(&bar, &layout, &model);
    let sizes = g.sizes(&model);
    // Each visible row's middle is that row.
    for i in 0..3 {
        let row = g.row_in(&sizes, i, 0.0);
        if row.y + row.height > g.list.y + g.list.height {
            break;
        }
        let [x, y] = [row.x + row.width * 0.5, row.y + row.height / 2.0];
        bar.pointer(x, y, &layout);
        assert_eq!(state(&bar).hover, Some(PanelHit::Row(i as u16)), "row {i}");
    }
    // The cross of the first, two-line row is in the middle of its height.
    let row = g.row_in(&sizes, 0, 0.0);
    let close = g.queue_row(row).close;
    assert!(close.y + close.height / 2.0 - row.y > g.row_h * 0.6);
    assert_eq!(
        click(&mut bar, &layout, &close),
        player(PlayerAction::QueueRemove(0))
    );
}

fn player(action: PlayerAction) -> Option<ToolbarEvent> {
    Some(ToolbarEvent::Player(action))
}

#[test]
fn dragging_across_rows_of_different_heights_moves_it_either_way() {
    let (mut bar, layout, model) =
        open_panel_over(ToolbarPlayer::Button, (1280.0, 720.0), &tall_model(6));
    let run = |bar: &mut Toolbar, from: usize, to: usize| {
        let g = tall_geom(bar, &layout, &model);
        let sizes = g.sizes(&model);
        let scroll = state(bar).shown[0];
        let start = g.row_in(&sizes, from, scroll);
        let [hx, hy] = g.queue_row(start).handle.centre();
        bar.pointer(hx, hy, &layout);
        let pressed = bar.press(hx, hy, &layout);
        assert_eq!(
            pressed,
            Some(ToolbarEvent::Absorbed),
            "{from} {start:?} {:?}",
            g.list
        );
        // The dragged row's middle over the middle of the target row.
        let target = g.row_in(&sizes, to, scroll);
        let grab = hy - start.y;
        let y = target.y + target.height / 2.0 - start.height / 2.0 + grab;
        bar.pointer(hx, y, &layout);
        assert_eq!(bar.drag_slot(&layout), Some((from as u16, to as u16)));
        bar.release(&layout)
    };
    // From a tall row down to a short one, and from a short one up over a tall one.
    assert_eq!(
        run(&mut bar, 0, 3),
        player(PlayerAction::QueueMove { from: 0, to: 3 })
    );
    assert_eq!(
        run(&mut bar, 1, 0),
        player(PlayerAction::QueueMove { from: 1, to: 0 })
    );
    assert_eq!(
        run(&mut bar, 2, 1),
        player(PlayerAction::QueueMove { from: 2, to: 1 })
    );
}

#[test]
fn scrolling_over_tall_rows_clamps_so_the_last_row_ends_at_the_windows_end() {
    let (mut bar, layout, model) =
        open_panel_over(ToolbarPlayer::Button, (1280.0, 720.0), &tall_model(12));
    let g = tall_geom(&bar, &layout, &model);
    let sizes = g.sizes(&model);
    let max = g.max_scroll_in(&sizes);
    assert!(max > 0.0 && max < 12.0);
    let [x, y] = g.list.centre();
    assert!(bar.scroll(500.0, x, y, &layout));
    assert!((state(&bar).scroll[0] - max).abs() < 1e-4);
    // At the end the last row's bottom is the list's bottom.
    let last = g.row_in(&sizes, 11, max);
    assert!(
        (last.y + last.height - (g.list.y + g.list.height)).abs() < 0.01,
        "{last:?} in {:?}",
        g.list
    );
    assert!(bar.scroll(-500.0, x, y, &layout));
    assert_eq!(state(&bar).scroll[0], 0.0);
    // Scroll and offset map back and forth.
    for scroll in [0.0, 0.5, 1.0, 2.25, max] {
        assert!((sizes.scroll_of(sizes.offset(scroll)) - scroll).abs() < 1e-3);
    }
}

// ---- ADR-0234: the playlist card, the add menu and the list animations ----

/// `m` carrying the tracks of playlist `index`, shared.
fn with_open(mut m: PlayerSnapshot, index: u16, tracks: usize) -> Arc<PlayerSnapshot> {
    m.open = Some(OpenPlaylist {
        index,
        tracks: (0..tracks)
            .map(|i| QueueRow {
                title: format!("Track {i}").into(),
                artist: "Artist".into(),
                set: i as u32,
                ..QueueRow::default()
            })
            .collect(),
    });
    Arc::new(m)
}

/// A toolbar with the card of playlist 1 (of 3) open over `tracks` tracks.
fn open_card(tracks: usize, on_song_select: bool) -> (Toolbar, ToolbarLayout, Arc<PlayerSnapshot>) {
    let shared = with_open(model(3, 3), 1, tracks);
    let (mut bar, layout, shared) =
        open_panel_over(ToolbarPlayer::Button, (1280.0, 720.0), &shared);
    to_tab(&mut bar, &layout, PanelTab::Playlists);
    let g = geom(&bar, &layout);
    let parts = g.playlist_row(g.row(1, 0.0), false);
    assert_eq!(
        click(&mut bar, &layout, &parts.collage),
        player(PlayerAction::PanelClick)
    );
    bar.sync_player(&shared, on_song_select);
    assert_eq!(state(&bar).detail, Some(1));
    (bar, layout, shared)
}

#[test]
fn a_click_on_a_playlist_opens_its_card_and_back_or_escape_closes_it() {
    let (mut bar, layout, model) = open_card(4, false);
    let st = state(&bar);
    assert_eq!(st.detail_len, 4);
    assert_eq!(st.shape().detail, Some((1, 4)));
    let g = geom(&bar, &layout);
    assert!(g.back.width > 0.0 && inside(&g.plate, &g.head_play) && inside(&g.plate, &g.list));
    assert!(inside(&g.plate, &g.foot_delete));
    // The back arrow closes it.
    assert_eq!(
        click(&mut bar, &layout, &g.back),
        player(PlayerAction::PanelClick)
    );
    assert_eq!(state(&bar).detail, None);
    // And so does Escape, which leaves the popup open.
    let g = geom(&bar, &layout);
    let parts = g.playlist_row(g.row(1, 0.0), false);
    click(&mut bar, &layout, &parts.collage);
    bar.sync_player(&model, false);
    assert_eq!(state(&bar).detail, Some(1));
    assert_eq!(bar.back(&layout), Some(ToolbarEvent::Absorbed));
    assert_eq!(state(&bar).detail, None);
    assert!(bar.panel_open());
    // Closing the panel forgets the card.
    click(&mut bar, &layout, &parts.collage);
    bar.sync_player(&model, false);
    assert_eq!(state(&bar).detail, Some(1));
    let queue = layout.player_rects(0.0).buttons[button::QUEUE as usize];
    click(&mut bar, &layout, &queue);
    bar.sync_player(&model, false);
    assert_eq!(state(&bar).detail, None);
}

#[test]
fn a_press_on_a_name_opens_the_card_at_once() {
    let shared = with_open(model(0, 3), 0, 2);
    let (mut bar, layout, _shared) =
        open_panel_over(ToolbarPlayer::Button, (1280.0, 720.0), &shared);
    to_tab(&mut bar, &layout, PanelTab::Playlists);
    let g = geom(&bar, &layout);
    let name = g.playlist_row(g.row(0, 0.0), false).text;
    bar.tick(1_000_000_000, &layout);
    click(&mut bar, &layout, &name);
    assert_eq!(state(&bar).detail, Some(0), "no waiting for a second click");
    assert_eq!(state(&bar).rename, None);
}

#[test]
fn the_card_renames_with_enter_and_escape_cancels() {
    use crate::settings_screen::SettingsInput;
    let (mut bar, layout, model) = open_card(3, false);
    let g = geom(&bar, &layout);
    click(&mut bar, &layout, &g.head_rename);
    assert!(matches!(state(&bar).rename, Some((1, _))));
    assert!(bar.is_editing());
    for c in "Mix".chars() {
        assert!(bar.key(SettingsInput::Type(c), &layout).is_some());
    }
    let event = bar.key(SettingsInput::Activate, &layout);
    assert_eq!(event, player(PlayerAction::PlaylistRename(1)));
    assert_eq!(bar.take_rename(), Some((1, "Mix".to_owned())));
    assert_eq!(state(&bar).detail, Some(1), "the card stays");
    // Escape drops a rename and keeps the card; the second one goes back.
    click(&mut bar, &layout, &g.head_rename);
    assert!(bar.is_renaming());
    assert_eq!(bar.back(&layout), Some(ToolbarEvent::Absorbed));
    assert!(!bar.is_renaming());
    assert_eq!(state(&bar).detail, Some(1));
    bar.sync_player(&model, false);
    assert_eq!(bar.take_rename(), None);
    // The pencil is the way in; play plays.
    assert_eq!(
        click(&mut bar, &layout, &g.head_play),
        player(PlayerAction::PlayPlaylist(1))
    );
}

#[test]
fn the_cards_delete_fires_only_when_the_hold_fills_and_closes_the_card() {
    let (mut bar, layout, _) = open_card(3, false);
    let g = geom(&bar, &layout);
    let confirm = Theme::ns(layout.theme.hold_confirm_ms);
    let [x, y] = g.foot_delete.centre();
    let mut now = 5_000_000_000;
    bar.tick(now, &layout);
    bar.pointer(x, y, &layout);
    assert_eq!(bar.press(x, y, &layout), Some(ToolbarEvent::Absorbed));
    assert!(state(&bar).hold.is_some());
    now += confirm / 2;
    assert_eq!(bar.tick(now, &layout), None, "half way");
    bar.release(&layout);
    now += 2 * confirm;
    assert_eq!(bar.tick(now, &layout), None, "let go early");
    assert_eq!(state(&bar).detail, Some(1));
    bar.pointer(x, y, &layout);
    bar.press(x, y, &layout);
    now += confirm + 1_000_000;
    assert_eq!(
        bar.tick(now, &layout),
        player(PlayerAction::PlaylistDelete(1))
    );
    assert_eq!(state(&bar).detail, None, "the card goes with the playlist");
    let removed = state(&bar).removed.expect("the row leaves the list");
    assert_eq!((removed.list, removed.row), (ListKind::Playlists, 1));
}

#[test]
fn the_card_removes_and_reorders_its_tracks_and_adds_the_selected_map() {
    let (mut bar, layout, model) = open_card(5, true);
    let g = geom(&bar, &layout);
    let sizes = g.sizes(&model);
    let parts = |i: usize| g.detail_row(g.row_in(&sizes, i, 0.0));
    assert_eq!(
        click(&mut bar, &layout, &parts(2).close),
        player(PlayerAction::PlaylistRemoveTrack {
            playlist: 1,
            index: 2
        })
    );
    let removed = state(&bar).removed.unwrap();
    assert_eq!((removed.list, removed.row), (ListKind::Detail, 2));
    // Dragging the first row by its handle to the third place.
    let [hx, hy] = parts(0).handle.centre();
    bar.pointer(hx, hy, &layout);
    bar.press(hx, hy, &layout);
    assert!(state(&bar).drag.is_some());
    let target = g.row_in(&sizes, 2, 0.0);
    bar.pointer(hx, target.y + target.height / 2.0, &layout);
    assert_eq!(
        bar.release(&layout),
        player(PlayerAction::PlaylistMoveTrack {
            playlist: 1,
            from: 0,
            to: 2
        })
    );
    // The same place is no move.
    bar.pointer(hx, hy, &layout);
    bar.press(hx, hy, &layout);
    assert_eq!(bar.release(&layout), None);
    // "+ Add selected map" only on the song select.
    assert_eq!(
        click(&mut bar, &layout, &g.foot_add),
        player(PlayerAction::PlaylistAddSelected(1))
    );
    bar.sync_player(&model, false);
    let g = geom(&bar, &layout);
    assert_eq!(g.foot_add.width, 0.0);
    assert!(g.foot_delete.width > g.foot_delete.height * 3.0);
}

#[test]
fn rows_of_the_card_wrap_and_are_hit_where_they_are_drawn() {
    let mut m = model(0, 3);
    m.open = Some(OpenPlaylist {
        index: 1,
        tracks: (0..6)
            .map(|i| QueueRow {
                title: format!("Track {i}").into(),
                artist: "Artist".into(),
                widths: if i % 2 == 0 {
                    [4000.0, 3000.0]
                } else {
                    [0.0; 2]
                },
                ..QueueRow::default()
            })
            .collect(),
    });
    let shared = Arc::new(m);
    let (mut bar, layout, shared) =
        open_panel_over(ToolbarPlayer::Button, (1280.0, 720.0), &shared);
    to_tab(&mut bar, &layout, PanelTab::Playlists);
    let g = tall_geom(&bar, &layout, &shared);
    let parts = g.playlist_row(g.row(1, 0.0), false);
    click(&mut bar, &layout, &parts.collage);
    bar.sync_player(&shared, false);
    let g = tall_geom(&bar, &layout, &shared);
    let sizes = g.sizes(&shared);
    assert!(sizes.height(0) > g.row_h * 1.5, "wraps");
    assert!(sizes.height(1) <= g.row_h + 0.01);
    assert!(g.list.height > g.row_h * g.visible.min(2) as f32);
    let mut at = 0;
    for i in 0..3 {
        let row = g.row_in(&sizes, i, 0.0);
        if row.y + row.height > g.list.y + g.list.height {
            break;
        }
        let [x, y] = [row.x + row.width * 0.5, row.y + row.height - 2.0];
        bar.pointer(x, y, &layout);
        assert_eq!(
            state(&bar).hover,
            Some(PanelHit::DetailRow(i as u16)),
            "row {i}"
        );
        at = i;
    }
    assert!(at >= 1);
    let close = g.detail_row(g.row_in(&sizes, 0, 0.0)).close;
    assert!(close.y + close.height / 2.0 - g.list.y > g.row_h * 0.6);
    assert_eq!(
        click(&mut bar, &layout, &close),
        player(PlayerAction::PlaylistRemoveTrack {
            playlist: 1,
            index: 0
        })
    );
}

#[test]
fn the_add_menu_checks_what_has_the_track_adds_once_and_makes_a_new_playlist() {
    let mut m = model(3, 3);
    // Playlist 0 has queue row 1.
    m.queue[1].in_playlists = 0b001;
    let shared = Arc::new(m);
    let (mut bar, layout, shared) =
        open_panel_over(ToolbarPlayer::Button, (1280.0, 720.0), &shared);
    let g = geom(&bar, &layout);
    let sizes = g.sizes(&shared);
    let plus = g.queue_row(g.row_in(&sizes, 1, 0.0)).add;
    assert_eq!(
        click(&mut bar, &layout, &plus),
        player(PlayerAction::PanelClick)
    );
    let menu = state(&bar).menu.expect("open");
    assert_eq!(menu.track, TrackRef::Queue(1));
    let mg = g.add_menu(&menu.anchor, 4, layout.window);
    let window = Rect {
        x: 0.0,
        y: 0.0,
        width: layout.window[0],
        height: layout.window[1],
    };
    assert!(inside(&window, &mg.rect));
    // A playlist that has it: the press adds nothing.
    assert_eq!(
        click(&mut bar, &layout, &mg.item(0, 0)),
        player(PlayerAction::PanelClick)
    );
    assert!(state(&bar).menu.is_none());
    // One that does not: it gets the track.
    click(&mut bar, &layout, &plus);
    assert_eq!(
        click(&mut bar, &layout, &mg.item(2, 0)),
        player(PlayerAction::PlaylistAddTrack {
            playlist: 2,
            track: TrackRef::Queue(1)
        })
    );
    // "New playlist": a playlist with the track, whose rename starts when it exists.
    click(&mut bar, &layout, &plus);
    assert_eq!(
        click(&mut bar, &layout, &mg.item(3, 0)),
        player(PlayerAction::PlaylistCreateWith(TrackRef::Queue(1)))
    );
    let mut grown = model(3, 4);
    grown.generation = 2;
    bar.sync_player(&Arc::new(grown), false);
    assert_eq!(state(&bar).rename.map(|r| r.0), Some(3));
    assert_eq!(state(&bar).tab, PanelTab::Playlists);
    bar.back(&layout);
    // A press outside only closes it; Escape closes it first.
    let g = geom(&bar, &layout);
    let _ = g;
    to_tab(&mut bar, &layout, PanelTab::Queue);
    let g = geom(&bar, &layout);
    let plus = g.queue_row(g.row_in(&g.sizes(&shared), 0, 0.0)).add;
    click(&mut bar, &layout, &plus);
    assert!(state(&bar).menu.is_some());
    assert_eq!(bar.back(&layout), Some(ToolbarEvent::Absorbed));
    assert!(state(&bar).menu.is_none() && bar.panel_open());
    click(&mut bar, &layout, &plus);
    let [x, y] = [layout.window[0] - 2.0, 2.0];
    assert_eq!(bar.press(x, y, &layout), Some(ToolbarEvent::Absorbed));
    assert!(state(&bar).menu.is_none());
}

#[test]
fn the_add_menu_stays_in_the_window_for_anchors_everywhere() {
    for (w, h) in [(1280.0_f32, 720.0_f32), (640.0, 360.0), (1920.0, 1080.0)] {
        let layout = layout_of(ToolbarPlayer::Button, w, h);
        let g = layout.panel_geom(&PanelShape::default());
        for count in [1, 4, 30] {
            for (fx, fy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0), (0.5, 0.5)] {
                let side = 22.0 * layout.scale;
                let anchor = Rect {
                    x: fx * (w - side),
                    y: fy * (h - side),
                    width: side,
                    height: side,
                };
                let m = g.add_menu(&anchor, count, layout.window);
                let window = Rect {
                    x: 0.0,
                    y: 0.0,
                    width: w,
                    height: h,
                };
                assert!(inside(&window, &m.rect), "{w}x{h} {count} {fx},{fy}");
                assert!(m.visible >= 1 && m.visible <= count.max(1));
            }
        }
    }
}

#[test]
fn the_song_selects_header_button_opens_the_menu_for_the_selected_map() {
    let (mut bar, layout, shared) =
        open_panel_over(ToolbarPlayer::Button, (1280.0, 720.0), &model(2, 2));
    // Not on the song select: no button.
    let plus = layout.header_add();
    bar.pointer(plus.centre()[0], plus.centre()[1], &layout);
    assert_ne!(state(&bar).hover, Some(PanelHit::AddHeader));
    bar.sync_player(&shared, true);
    assert_eq!(
        click(&mut bar, &layout, &plus),
        player(PlayerAction::PanelClick)
    );
    assert_eq!(state(&bar).menu.map(|m| m.track), Some(TrackRef::Selected));
    // It works with the panel shut, too.
    bar.back(&layout);
    let queue = layout.player_rects(0.0).buttons[button::QUEUE as usize];
    click(&mut bar, &layout, &queue);
    bar.sync_player(&shared, true);
    assert!(!bar.panel_open());
    click(&mut bar, &layout, &plus);
    assert_eq!(state(&bar).menu.map(|m| m.track), Some(TrackRef::Selected));
    // The now playing row's "+" asks for the playing track.
    bar.back(&layout);
    click(&mut bar, &layout, &queue);
    let mut playing = model(2, 2);
    playing.playing = true;
    let playing = Arc::new(playing);
    bar.sync_player(&playing, false);
    let g = geom(&bar, &layout);
    click(&mut bar, &layout, &g.playing_row(true).add);
    assert_eq!(state(&bar).menu.map(|m| m.track), Some(TrackRef::Playing));
}

#[test]
fn the_wheel_scrolls_the_cards_list_not_the_tabs() {
    let (mut bar, layout, _) = open_card(40, false);
    let g = geom(&bar, &layout);
    let [x, y] = g.list.centre();
    assert!(bar.scroll(3.0, x, y, &layout));
    let st = state(&bar);
    assert!(st.scroll[2] > 0.0 && st.scroll[0] == 0.0 && st.scroll[1] == 0.0);
    assert_eq!(st.scroll_now(), st.scroll[2]);
}

/// What a draw of the panel needs.
struct Canvas {
    type_setter: crate::menu::view::Typesetter,
    shapes: slam_render::shape::ShapeBatch,
    text: slam_render::sprite::SpriteBatch,
    glyphs: slam_text::GlyphCache,
}

impl Canvas {
    fn new(theme: &Theme) -> Canvas {
        let registry = Arc::new(slam_text::FontRegistry::with_builtin());
        let limits = slam_render::Limits {
            max_texture_size: 4096,
            max_uniform_block_size: 16384,
            max_uniform_buffer_slots: 12,
            max_texture_slots: 16,
        };
        Canvas {
            type_setter: crate::menu::view::Typesetter::new(
                Arc::clone(&registry),
                theme.font_weight,
            ),
            shapes: slam_render::shape::ShapeBatch::with_capacity(4096),
            text: slam_render::sprite::SpriteBatch::with_capacity(4096),
            glyphs: slam_text::glyph_atlas(registry, &slam_text::GlyphAtlasConfig::new(limits))
                .unwrap(),
        }
    }
}

fn white() -> slam_render::atlas::AtlasRegion {
    slam_render::atlas::AtlasRegion {
        texture: slam_render::textures::TextureId(0),
        origin: slam_render::Origin::new(0, 0),
        size: slam_render::Extent::new(1, 1),
        uv: slam_render::atlas::UvRect::FULL,
    }
}

/// Draws the panel once at `now_ns`; how many shapes and sprites it made.
fn draw(
    view: &mut super::panel_view::PanelView,
    canvas: &mut Canvas,
    bar: &Toolbar,
    layout: &ToolbarLayout,
    model: &Arc<PlayerSnapshot>,
    now_ns: u64,
) -> (usize, usize) {
    canvas.shapes.clear();
    canvas.text.clear();
    let words = NowPlayingText {
        key: 1,
        title: "T".into(),
        artist: "A".into(),
        widths: [10.0; 2],
        subtitle: 0.0,
        look: [0.0, 0.5],
        model: Arc::clone(model),
    };
    let frame = bar.frame(true, 0).player.expect("open");
    view.push(
        &mut canvas.type_setter,
        &mut canvas.shapes,
        &mut canvas.text,
        &mut canvas.glyphs,
        layout,
        &frame,
        true,
        &NowPlayingFrame {
            available: true,
            ..NowPlayingFrame::default()
        },
        &words,
        &PlayerArt::default(),
        now_ns,
        white(),
    );
    (canvas.shapes.len(), canvas.text.len())
}

#[test]
fn nothing_slides_out_of_the_plate_while_the_card_opens_and_closes() {
    let (mut bar, layout, model) = open_card(4, false);
    let theme = layout.theme;
    let mut canvas = Canvas::new(&theme);
    let mut view = super::panel_view::PanelView::new(&PanelLabels::default(), theme);
    let ms = |n: u64| n * 1_000_000;
    let mut now = ms(1000);
    for _ in 0..30 {
        now += ms(16);
        draw(&mut view, &mut canvas, &bar, &layout, &model, now);
    }
    let g = geom(&bar, &layout);
    let (left, right) = (g.plate.x - 2.0, g.plate.x + g.plate.width + 2.0);
    // Every visible quad of the shapes and of the texts stays over the plate; a quad cut
    // away collapses to a point.
    let inside = |canvas: &Canvas, mix: f32| {
        let shapes = canvas
            .shapes
            .vertices()
            .chunks(4)
            .map(|q| q.iter().map(|v| v.position).collect::<Vec<_>>());
        let texts = canvas
            .text
            .vertices()
            .chunks(4)
            .map(|q| q.iter().map(|v| v.position).collect::<Vec<_>>());
        for quad in shapes.chain(texts) {
            if quad.iter().all(|p| *p == quad[0]) {
                continue;
            }
            for p in &quad {
                assert!(
                    p[0] >= left && p[0] <= right,
                    "quad at {} outside {left}..{right} (mix {mix})",
                    p[0]
                );
            }
        }
    };
    let mut run = |bar: &Toolbar, now: &mut u64| {
        let mut seen_mid = false;
        for _ in 0..30 {
            *now += ms(16);
            draw(&mut view, &mut canvas, bar, &layout, &model, *now);
            let mix = view.detail_mix();
            seen_mid |= mix > 0.1 && mix < 0.9;
            inside(&canvas, mix);
        }
        seen_mid
    };
    // Closing.
    click(&mut bar, &layout, &g.back);
    assert!(run(&bar, &mut now), "the closing was caught half way");
    // Opening again.
    let g = geom(&bar, &layout);
    let parts = g.playlist_row(g.row(1, 0.0), false);
    click(&mut bar, &layout, &parts.collage);
    bar.sync_player(&model, false);
    assert!(run(&bar, &mut now), "the opening was caught half way");
}

#[test]
fn the_card_slides_in_and_out_on_the_popup_curve_and_the_plate_follows() {
    let (mut bar, layout, model) = open_card(4, false);
    let theme = layout.theme;
    let mut canvas = Canvas::new(&theme);
    let mut view = super::panel_view::PanelView::new(&PanelLabels::default(), theme);
    // Closed first: the panel opens with the tabs.
    let mut closed = Toolbar::new();
    closed.set_pins(&[1]);
    let _ = closed;
    let ms = |n: u64| n * 1_000_000;
    // The card is open from the start of this view: it is already there (no slide on open).
    let mut now = ms(1000);
    for _ in 0..30 {
        now += ms(16);
        draw(&mut view, &mut canvas, &bar, &layout, &model, now);
    }
    assert_eq!(view.detail_mix(), 1.0);
    let card_h = view.plate_height(&layout, &state(&bar), &model, now);
    // Back: the card goes out in the popup motion's close time, monotonically.
    let g = geom(&bar, &layout);
    click(&mut bar, &layout, &g.back);
    let mut last = 1.0;
    let mut mid = None;
    for step in 1..=40_u64 {
        now += ms(16);
        draw(&mut view, &mut canvas, &bar, &layout, &model, now);
        let mix = view.detail_mix();
        assert!(mix <= last + 1e-6, "monotonic");
        last = mix;
        if step == 5 {
            mid = Some(mix);
            assert_eq!(
                view.row_alpha(0, &theme, now, true),
                1.0,
                "outgoing card rows stay visible"
            );
            assert_eq!(
                view.row_alpha(0, &theme, now, false),
                1.0,
                "the tabs retain their completed wave"
            );
        }
    }
    assert!(
        mid.unwrap() > 0.0 && mid.unwrap() < 1.0,
        "in between at 80 ms"
    );
    assert_eq!(view.detail_mix(), 0.0, "gone after the close time");
    let tabs_h = view.plate_height(&layout, &state(&bar), &model, now);
    assert!(
        tabs_h > 0.0 && (tabs_h - card_h).abs() > 1.0,
        "the plate changed height"
    );
    // And in again: the plate heads for the card's height.
    let rows = g.playlist_row(g.row(1, 0.0), false);
    let _ = rows;
    let tab = geom(&bar, &layout);
    let parts = tab.playlist_row(tab.row(1, 0.0), false);
    click(&mut bar, &layout, &parts.collage);
    bar.sync_player(&model, false);
    let mut previous = 0.0;
    for step in 0..40 {
        now += ms(16);
        draw(&mut view, &mut canvas, &bar, &layout, &model, now);
        if step == 4 {
            assert_eq!(
                view.row_alpha(0, &theme, now, false),
                1.0,
                "outgoing tab rows stay visible"
            );
            let incoming = view.row_alpha(0, &theme, now, true);
            assert!(incoming > 0.0 && incoming < 1.0, "{incoming}");
        }
        let mix = view.detail_mix();
        assert!(mix >= previous - 1e-6);
        previous = mix;
    }
    assert_eq!(view.detail_mix(), 1.0);
    let settled = view.plate_height(&layout, &state(&bar), &model, now);
    assert!((settled - card_h).abs() < 0.5, "{settled} vs {card_h}");
}

#[test]
fn with_animations_off_the_card_and_the_rows_are_at_once() {
    let off = Theme {
        animations: crate::theme::Animations::Off,
        ..Theme::default()
    };
    let layout = ToolbarLayout::new(
        1280.0,
        720.0,
        &Theme {
            pinned_style: PinnedStyle::Icons,
            ..off
        },
        1,
    )
    .with_player_text([110.0, 60.0]);
    let model = with_open(model(3, 3), 1, 3);
    let mut bar = Toolbar::new();
    bar.set_pins(&[1]);
    bar.show_player(0);
    let queue = layout.player_rects(0.0).buttons[button::QUEUE as usize];
    click(&mut bar, &layout, &queue);
    bar.sync_player(&model, false);
    let mut canvas = Canvas::new(&layout.theme);
    let mut view = super::panel_view::PanelView::new(&PanelLabels::default(), layout.theme);
    let mut now = 1_000_000_000;
    draw(&mut view, &mut canvas, &bar, &layout, &model, now);
    to_tab(&mut bar, &layout, PanelTab::Playlists);
    let g = geom(&bar, &layout);
    click(
        &mut bar,
        &layout,
        &g.playlist_row(g.row(1, 0.0), false).collage,
    );
    bar.sync_player(&model, false);
    now += 16_000_000;
    draw(&mut view, &mut canvas, &bar, &layout, &model, now);
    assert_eq!(view.detail_mix(), 1.0, "on the first frame");
}

#[test]
fn a_row_that_comes_in_is_noted_where_it_is_and_the_removed_one_leaves_a_ghost() {
    let theme = Theme {
        pinned_style: PinnedStyle::Icons,
        ..Theme::default()
    };
    let layout = ToolbarLayout::new(1280.0, 720.0, &theme, 1).with_player_text([110.0, 60.0]);
    let four = Arc::new(model(4, 3));
    let (mut bar, layout, four) = {
        let _ = &layout;
        open_panel_over(ToolbarPlayer::Button, (1280.0, 720.0), &four)
    };
    let mut canvas = Canvas::new(&layout.theme);
    let mut view = super::panel_view::PanelView::new(&PanelLabels::default(), layout.theme);
    let ms = |n: u64| n * 1_000_000;
    let mut now = ms(1000);
    bar.tick(now, &layout);
    for _ in 0..30 {
        now += ms(16);
        draw(&mut view, &mut canvas, &bar, &layout, &four, now);
    }
    // A track is added in the middle of the queue.
    let mut five = model(5, 3);
    five.generation = 2;
    five.queue[0].set = 0;
    five.queue.swap(2, 4);
    let five = Arc::new(five);
    bar.sync_player(&five, false);
    now += ms(16);
    draw(&mut view, &mut canvas, &bar, &layout, &five, now);
    assert!(view.grown(0).is_some(), "noted");
    // The queue loses a row: the ghost is drawn while it leaves, and not after.
    let g = geom(&bar, &layout);
    let sizes = g.sizes(&five);
    now += ms(500);
    bar.tick(now, &layout);
    click(
        &mut bar,
        &layout,
        &g.queue_row(g.row_in(&sizes, 1, 0.0)).close,
    );
    let mut fewer = model(4, 3);
    fewer.generation = 3;
    let fewer = Arc::new(fewer);
    bar.sync_player(&fewer, false);
    now += ms(30);
    let (leaving, _) = draw(&mut view, &mut canvas, &bar, &layout, &fewer, now);
    now += ms(600);
    bar.tick(now, &layout);
    let (settled, _) = draw(&mut view, &mut canvas, &bar, &layout, &fewer, now);
    assert!(
        leaving > settled,
        "{leaving} shapes while leaving, {settled} after"
    );
}

/// Frames until the glyphs are ready and the rows have settled; the last one stays drawn.
fn settle(
    view: &mut super::panel_view::PanelView,
    canvas: &mut Canvas,
    bar: &mut Toolbar,
    layout: &ToolbarLayout,
    model: &Arc<PlayerSnapshot>,
    what: &str,
) {
    let mut now = 1_000_000_000;
    let (mut device, mut textures) = (
        UploadDevice::default(),
        slam_render::textures::Textures::with_capacity(16),
    );
    let mut steady = 0;
    let mut last = 0;
    for _ in 0..3000 {
        now += 16_000_000;
        bar.tick(now, layout);
        canvas.glyphs.process(&mut device, &mut textures);
        let (_, quads) = draw(view, canvas, bar, layout, model, now);
        // On a busy machine a glyph may take longer than the frames counted here.
        steady = if quads == last && quads > 40 && canvas.glyphs.all_ready() {
            steady + 1
        } else {
            0
        };
        last = quads;
        if steady >= 30 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(steady >= 30, "{what}: the text never got ready");
}

#[test]
fn rows_under_the_lists_edge_draw_nothing_over_the_footer() {
    for what in ["queue", "playlists", "detail"] {
        let (mut bar, layout, model) = if what == "detail" {
            open_card(30, false)
        } else {
            let (bar, layout, model) = open_panel(ToolbarPlayer::Button, (1280.0, 720.0), 30, 30);
            (bar, layout, Arc::new(model))
        };
        if what != "detail" {
            let tab = if what == "queue" {
                PanelTab::Queue
            } else {
                PanelTab::Playlists
            };
            to_tab(&mut bar, &layout, tab);
        }
        let g = geom(&bar, &layout);
        // A scroll that leaves a row cut by the list's bottom edge.
        let [x, y] = g.list.centre();
        assert!(bar.scroll(2.4, x, y, &layout), "{what}");
        let mut canvas = Canvas::new(&layout.theme);
        let mut view = super::panel_view::PanelView::new(&PanelLabels::default(), layout.theme);
        settle(&mut view, &mut canvas, &mut bar, &layout, &model, what);
        let g = geom(&bar, &layout);
        let (top, bottom) = (g.list.y, g.list.y + g.list.height);
        let mut cut = 0;
        // Text: nothing of a glyph lies outside the list's window where a row could put it.
        for quad in canvas.text.vertices().as_chunks::<4>().0 {
            let (low_edge, high_edge) = (quad[0].position[1], quad[3].position[1]);
            if high_edge <= low_edge {
                continue;
            }
            let footer = bottom + g.row_h;
            assert!(
                !(high_edge > bottom + 0.01 && low_edge < bottom - 0.01 && high_edge < footer),
                "{what}: text {low_edge}..{high_edge} crosses the edge {bottom}"
            );
            cut += usize::from((high_edge - bottom).abs() < 0.01);
        }
        assert!(cut > 0, "{what}: a row is cut by the edge");
        // Plates and thumbnails: no shape of a row crosses the window's edges.
        let mut shapes_cut = 0;
        for quad in canvas.shapes.vertices().as_chunks::<4>().0 {
            let (a, b) = (quad[0].position[1], quad[3].position[1]);
            if b <= a {
                continue;
            }
            let crosses_bottom = a >= top - 0.01 && a < bottom - 0.01 && b > bottom + 0.01;
            let crosses_top = a < top - 0.01 && b > top + 0.01 && b <= bottom + 0.01;
            assert!(
                !crosses_bottom && !crosses_top,
                "{what}: a shape {a}..{b} crosses the list {top}..{bottom}"
            );
            shapes_cut += usize::from((b - bottom).abs() < 0.01 && a < bottom - 1.0);
        }
        assert!(shapes_cut > 0, "{what}: a row's plate is cut by the edge");
    }
}

/// Takes texture uploads, so that glyphs get ready; nothing else is reached.
#[derive(Default)]
struct UploadDevice {
    next: u32,
}

impl slam_render::Device for UploadDevice {
    type Texture = u32;
    type Buffer = ();
    type Pipeline = ();
    type RenderTarget = ();

    fn limits(&self) -> slam_render::Limits {
        slam_render::Limits {
            max_texture_size: 4096,
            max_uniform_block_size: 16384,
            max_uniform_buffer_slots: 12,
            max_texture_slots: 16,
        }
    }
    fn create_texture(
        &mut self,
        _: &slam_render::TextureDesc,
        _: Option<&[u8]>,
    ) -> Result<u32, slam_render::DeviceError> {
        self.next += 1;
        Ok(self.next)
    }
    fn destroy_texture(&mut self, _: u32) {}
    fn write_texture(
        &mut self,
        _: &u32,
        _: slam_render::Origin,
        _: slam_render::Extent,
        _: &[u8],
    ) -> Result<(), slam_render::DescError> {
        Ok(())
    }
    fn create_buffer(
        &mut self,
        _: &slam_render::BufferDesc,
        _: Option<&[u8]>,
    ) -> Result<(), slam_render::DeviceError> {
        unimplemented!()
    }
    fn destroy_buffer(&mut self, _: ()) {
        unimplemented!()
    }
    fn write_buffer(&mut self, _: &(), _: u64, _: &[u8]) -> Result<(), slam_render::DescError> {
        unimplemented!()
    }
    fn create_pipeline(
        &mut self,
        _: &slam_render::PipelineDesc<'_>,
    ) -> Result<(), slam_render::DeviceError> {
        unimplemented!()
    }
    fn destroy_pipeline(&mut self, _: ()) {
        unimplemented!()
    }
    fn create_render_target(
        &mut self,
        _: &slam_render::RenderTargetDesc,
    ) -> Result<(), slam_render::DeviceError> {
        unimplemented!()
    }
    fn destroy_render_target(&mut self, _: ()) {
        unimplemented!()
    }
    fn render_target_texture<'a>(&self, _: &'a ()) -> &'a u32 {
        unimplemented!()
    }
    fn begin_frame(&mut self, _: slam_render::Color) -> slam_render::Extent {
        unimplemented!()
    }
    fn begin_pass(&mut self, _: Option<&()>, _: Option<slam_render::Color>) -> slam_render::Extent {
        unimplemented!()
    }
    fn set_pipeline(&mut self, _: &()) {
        unimplemented!()
    }
    fn set_vertex_buffer(&mut self, _: &(), _: u64) -> Result<(), slam_render::DrawError> {
        unimplemented!()
    }
    fn set_index_buffer(
        &mut self,
        _: &(),
        _: slam_render::IndexFormat,
    ) -> Result<(), slam_render::DrawError> {
        unimplemented!()
    }
    fn set_uniform_buffer(&mut self, _: u32, _: &()) -> Result<(), slam_render::DrawError> {
        unimplemented!()
    }
    fn set_texture(&mut self, _: u32, _: &u32) -> Result<(), slam_render::DrawError> {
        unimplemented!()
    }
    fn draw(&mut self, _: std::ops::Range<u32>) -> Result<(), slam_render::DrawError> {
        unimplemented!()
    }
    fn draw_indexed(&mut self, _: std::ops::Range<u32>) -> Result<(), slam_render::DrawError> {
        unimplemented!()
    }
    fn present(&mut self) -> Result<(), slam_render::DeviceError> {
        unimplemented!()
    }
}

#[test]
fn the_add_menu_closes_when_the_queue_moved_under_its_track() {
    let (mut bar, layout, m) = open_panel(ToolbarPlayer::Button, (1280.0, 720.0), 3, 2);
    let g = geom(&bar, &layout);
    let plus = g.queue_row(g.row_in(&g.sizes(&m), 1, 0.0)).add;
    click(&mut bar, &layout, &plus);
    assert!(state(&bar).menu.is_some());
    // A song ended: the queue is one shorter and row 1 is another track.
    let mut next = model(2, 2);
    next.generation = 2;
    bar.sync_player(&Arc::new(next), false);
    assert!(state(&bar).menu.is_none());
}

#[test]
fn closing_the_panel_any_way_drops_a_rename() {
    for how in 0..3 {
        let (mut bar, layout, m) = open_panel(ToolbarPlayer::Button, (1280.0, 720.0), 0, 2);
        to_tab(&mut bar, &layout, PanelTab::Playlists);
        let g = geom(&bar, &layout);
        click(
            &mut bar,
            &layout,
            &g.playlist_row(g.row(1, 0.0), false).rename,
        );
        sync(&mut bar, &m, false);
        assert!(bar.is_renaming());
        match how {
            0 => bar.close_player(),
            1 => {
                let [x, y] = layout.player_rects(0.0).buttons[button::QUEUE as usize].centre();
                bar.press(x, y, &layout);
            }
            _ => {
                bar.player_outside(None);
            }
        }
        assert!(!bar.is_renaming(), "way {how}");
        sync(&mut bar, &m, false);
        bar.show_player(0);
        sync(&mut bar, &m, false);
        assert!(
            state_open(&bar).is_none_or(|f| f.rename.is_none()),
            "way {how}"
        );
    }
}

fn state_open(bar: &Toolbar) -> Option<PanelFrame> {
    bar.frame(true, 0).player.map(|p| p.panel)
}

#[test]
fn header_tip_fades_after_leaving_or_opening_the_add_menu() {
    for mode in [
        crate::theme::Animations::Full,
        crate::theme::Animations::Reduced,
        crate::theme::Animations::Off,
    ] {
        let theme = theme(ToolbarPlayer::Pill).with_animations(mode, 1.0);
        let layout = ToolbarLayout::new(1280.0, 720.0, &theme, 1);
        let shared = Arc::new(model(3, 3));
        let mut bar = Toolbar::new();
        bar.show_player(0);
        bar.sync_player(&shared, true);
        let mut canvas = Canvas::new(&theme);
        let mut view = super::panel_view::PanelView::new(&PanelLabels::default(), theme);
        let plus = layout.header_add();
        let [x, y] = plus.centre();
        let mut now = 1_000_000_000;
        let mut overlays = |view: &mut super::panel_view::PanelView, bar: &Toolbar, now_ns| {
            draw(view, &mut canvas, bar, &layout, &shared, now_ns);
            view.push_overlays(
                &mut canvas.type_setter,
                &mut canvas.shapes,
                &mut canvas.text,
                &mut canvas.glyphs,
                &layout,
                &bar.player_frame().unwrap(),
                now_ns,
                white(),
            );
            view.tooltip_opacity()
        };
        // The panel is shut. Moving away must still clear its header hover.
        bar.pointer(x, y, &layout);
        assert_eq!(state(&bar).hover, Some(PanelHit::AddHeader));
        let first = overlays(&mut view, &bar, now);
        assert_eq!(first, f32::from(mode == crate::theme::Animations::Off));
        for _ in 0..45 {
            now += 16_000_000;
            overlays(&mut view, &bar, now);
        }
        assert_eq!(view.tooltip_opacity(), 1.0);
        bar.pointer(0.0, 0.0, &layout);
        assert_eq!(state(&bar).hover, None);
        now += 16_000_000;
        let fade = overlays(&mut view, &bar, now);
        if mode == crate::theme::Animations::Off {
            assert_eq!(fade, 0.0);
        } else {
            assert!(fade > 0.0 && fade < 1.0, "{fade}");
        }
        for _ in 0..15 {
            now += 16_000_000;
            overlays(&mut view, &bar, now);
        }
        assert_eq!(view.tooltip_opacity(), 0.0);
        bar.pointer(x, y, &layout);
        for _ in 0..45 {
            now += 16_000_000;
            overlays(&mut view, &bar, now);
        }
        assert_eq!(view.tooltip_opacity(), 1.0);
        click(&mut bar, &layout, &plus);
        assert!(state(&bar).menu.is_some());
        assert_eq!(state(&bar).hover, None);
        for _ in 0..15 {
            now += 16_000_000;
            overlays(&mut view, &bar, now);
        }
        assert_eq!(view.tooltip_opacity(), 0.0);
        bar.close_player();
        bar.show_player(now);
        assert_eq!(state(&bar).hover, None);
        assert!(state(&bar).menu.is_none());
    }
}

#[test]
fn removing_a_track_preserves_its_gap_and_hits_follow_the_moving_rows() {
    for detail in [false, true] {
        let (mut bar, layout, shared) = if detail {
            open_card(3, false)
        } else {
            let (bar, layout, model) = open_panel(ToolbarPlayer::Button, (1280.0, 720.0), 3, 3);
            (bar, layout, Arc::new(model))
        };
        let start = 1_000_000_000;
        bar.tick(start, &layout);
        let old = bar.panel_geom(&layout).unwrap();
        let sizes = old.sizes(&shared);
        let row = old.row_in(&sizes, 0, 0.0);
        let close = if detail {
            old.detail_row(row).close
        } else {
            old.queue_row(row).close
        };
        click(&mut bar, &layout, &close);
        let mut changed = (*shared).clone();
        changed.generation += 1;
        if detail {
            changed.open.as_mut().unwrap().tracks.remove(0);
        } else {
            changed.queue.remove(0);
        }
        let changed = Arc::new(changed);
        bar.sync_player(&changed, false);
        let g = bar.panel_geom(&layout).unwrap();
        let sizes = g.sizes(&changed);
        assert!((g.list.height - old.list.height).abs() < 0.1);
        assert!((g.row_in(&sizes, 0, 0.0).y - (row.y + row.height)).abs() < 0.1);
        assert_eq!(
            g.row_at_in(&sizes, row.centre()[0], row.centre()[1], 0.0),
            None
        );
        let duration = Theme::ns(layout.theme.player_remove_ms);
        bar.tick(start + duration / 2, &layout);
        let mid = bar.panel_geom(&layout).unwrap();
        let mid_row = mid.row_in(&mid.sizes(&changed), 0, 0.0);
        assert!(mid_row.y > row.y && mid_row.y < row.y + row.height);
        let [x, y] = mid_row.centre();
        bar.pointer(x, y, &layout);
        assert_eq!(
            state(&bar).hover,
            Some(if detail {
                PanelHit::DetailRow(0)
            } else {
                PanelHit::Row(0)
            })
        );
        bar.tick(start + duration, &layout);
        let end = bar.panel_geom(&layout).unwrap();
        assert_eq!(state(&bar).removed, None);
        assert_eq!(end.row_in(&end.sizes(&changed), 0, 0.0).y, row.y);
    }
}

#[test]
fn the_last_track_has_a_ghost_even_after_a_second_snapshot_arrives() {
    for detail in [false, true] {
        let (mut bar, layout, shared) = if detail {
            open_card(1, false)
        } else {
            let (bar, layout, model) = open_panel(ToolbarPlayer::Button, (1280.0, 720.0), 1, 3);
            (bar, layout, Arc::new(model))
        };
        let mut canvas = Canvas::new(&layout.theme);
        let mut view = super::panel_view::PanelView::new(&PanelLabels::default(), layout.theme);
        let start = 2_000_000_000;
        for n in 0..40 {
            draw(
                &mut view,
                &mut canvas,
                &bar,
                &layout,
                &shared,
                start - 640_000_000 + n * 16_000_000,
            );
        }
        bar.tick(start, &layout);
        let g = bar.panel_geom(&layout).unwrap();
        let row = g.row_in(&g.sizes(&shared), 0, 0.0);
        let close = if detail {
            g.detail_row(row).close
        } else {
            g.queue_row(row).close
        };
        click(&mut bar, &layout, &close);
        let mut changed = (*shared).clone();
        changed.generation += 1;
        if detail {
            changed.open.as_mut().unwrap().tracks.clear();
        } else {
            changed.queue.clear();
        }
        let changed = Arc::new(changed);
        bar.sync_player(&changed, false);
        draw(
            &mut view,
            &mut canvas,
            &bar,
            &layout,
            &changed,
            start + 16_000_000,
        );
        assert!(view.leaving_row().is_some());
        let mut refreshed = (*changed).clone();
        refreshed.generation += 1;
        refreshed.shuffle = !refreshed.shuffle;
        let refreshed = Arc::new(refreshed);
        bar.sync_player(&refreshed, false);
        let (leaving, _) = draw(
            &mut view,
            &mut canvas,
            &bar,
            &layout,
            &refreshed,
            start + 32_000_000,
        );
        assert!(view.leaving_row().is_some());
        let end = start + Theme::ns(layout.theme.player_remove_ms) + 1;
        bar.tick(end, &layout);
        let (settled, _) = draw(&mut view, &mut canvas, &bar, &layout, &refreshed, end);
        assert!(view.leaving_row().is_none());
        assert!(
            leaving > settled,
            "{leaving} shapes while leaving, {settled} settled"
        );
    }
}

#[test]
fn closing_the_player_fades_its_tip_even_without_another_pointer_event() {
    let theme = theme(ToolbarPlayer::Pill);
    let layout = ToolbarLayout::new(1280.0, 720.0, &theme, 1);
    let shared = Arc::new(model(3, 3));
    let mut bar = Toolbar::new();
    bar.show_player(0);
    bar.sync_player(&shared, true);
    let [x, y] = layout.header_add().centre();
    bar.pointer(x, y, &layout);
    let mut canvas = Canvas::new(&theme);
    let mut view = PlayerView::new("", &PanelLabels::default(), theme);
    view.lay_out(&mut canvas.type_setter, &theme, layout.scale);
    let words = NowPlayingText {
        model: shared,
        ..NowPlayingText::default()
    };
    let mut draw = |view: &mut PlayerView, bar: &Toolbar, now_ns| {
        canvas.shapes.clear();
        canvas.text.clear();
        view.push(
            &mut canvas.type_setter,
            &mut canvas.shapes,
            &mut canvas.text,
            &mut canvas.glyphs,
            &layout,
            bar.player_frame().as_ref(),
            &NowPlayingFrame::default(),
            &words,
            &PlayerArt::default(),
            now_ns,
            white(),
        );
        view.panel.tooltip_opacity()
    };
    let mut now = 1_000_000_000;
    for _ in 0..50 {
        now += 16_000_000;
        draw(&mut view, &bar, now);
    }
    assert_eq!(view.panel.tooltip_opacity(), 1.0);
    bar.close_player();
    now += 16_000_000;
    let fading = draw(&mut view, &bar, now);
    assert!(fading > 0.0 && fading < 1.0, "{fading}");
    for _ in 0..20 {
        now += 16_000_000;
        draw(&mut view, &bar, now);
    }
    assert_eq!(view.panel.tooltip_opacity(), 0.0);
    bar.show_player(now);
    assert_eq!(draw(&mut view, &bar, now + 16_000_000), 0.0);
}
