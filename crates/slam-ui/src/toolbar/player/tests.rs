use super::*;
use crate::settings_screen::icons;
use crate::settings_screen::{RowKind, widget_of};
use crate::theme::Theme;
use crate::toolbar::{Repeat, ToolbarFrame};

const W: f32 = 1280.0;
const H: f32 = 720.0;

fn layout(pins: usize) -> ToolbarLayout {
    let theme = Theme {
        pinned_style: crate::toolbar::PinnedStyle::Icons,
        ..Theme::default()
    };
    ToolbarLayout::new(W, H, &theme, pins)
}

fn open_bar(pins: usize) -> (Toolbar, ToolbarLayout) {
    let mut bar = Toolbar::new();
    bar.set_pins(&[1, 2, 3][..pins]);
    bar.show_player(0);
    (bar, layout(pins))
}

#[test]
fn the_button_sits_left_of_the_pins_and_is_found_by_point() {
    let layout = layout(2);
    let [x, y] = layout.player.centre();
    assert_eq!(layout.target_at(x, y), Some(Target::Player));
    let pins = layout.pins();
    assert!(layout.player.x > pins[1].x);
    assert!(layout.player.x + layout.player.width <= layout.clock.x + 0.01);
    // No pin overlaps it.
    assert!(pins[1].x + pins[1].width <= layout.player.x + 0.01);
}

#[test]
fn the_popup_is_under_the_bar_within_the_window_and_holds_its_parts() {
    for width in [1280.0, 420.0] {
        let layout = ToolbarLayout::new(width, H, &Theme::default(), 3);
        let r = layout.player_rects(0.0);
        assert!(r.popup.y >= layout.height());
        assert!(r.popup.x >= 0.0 && r.popup.x + r.popup.width <= width + 0.01);
        let inside = |rect: &Rect| {
            rect.x >= r.popup.x - 0.01
                && rect.x + rect.width <= r.popup.x + r.popup.width + 0.01
                && rect.y >= r.popup.y - 0.01
                && rect.y + rect.height <= r.popup.y + r.popup.height + 0.01
        };
        for rect in [&r.title, &r.artist, &r.bar, &r.elapsed, &r.total, &r.header]
            .into_iter()
            .chain(&r.buttons)
        {
            assert!(inside(rect), "{rect:?} in {:?}", r.popup);
        }
        // From top to bottom: texts, bar, times, buttons; buttons left to right, the queue
        // on the right.
        assert!(r.title.y < r.artist.y && r.artist.y + r.artist.height <= r.bar.y);
        assert!(r.bar.y + r.bar.height <= r.elapsed.y);
        assert!(r.elapsed.y + r.elapsed.height <= r.buttons[0].y);
        for pair in r.buttons.windows(2) {
            assert!(pair[0].x + pair[0].width <= pair[1].x);
        }
    }
}

#[test]
fn the_card_is_as_wide_as_its_token_at_unit_scale() {
    let layout = ToolbarLayout::new(1366.0, 768.0, &Theme::default(), 0);
    assert!((layout.player_rects(0.0).popup.width - Theme::default().player_width).abs() < 0.01);
}

#[test]
fn a_position_on_the_bar_maps_to_a_share_of_the_track() {
    let layout = layout(0);
    let bar = layout.player_rects(0.0).bar;
    assert_eq!(layout.seek_fraction(bar.x), 0.0);
    assert!((layout.seek_fraction(bar.x + bar.width / 2.0) - 0.5).abs() < 1e-6);
    assert_eq!(layout.seek_fraction(bar.x + bar.width), 1.0);
    assert_eq!(layout.seek_fraction(bar.x - 50.0), 0.0);
    assert_eq!(layout.seek_fraction(bar.x + bar.width + 50.0), 1.0);
}

#[test]
fn progress_follows_position_and_length() {
    let frame = |position_ms, length_ms| NowPlayingFrame {
        available: true,
        paused: false,
        position_ms,
        length_ms,
        beat: None,
        stars: None,
    };
    assert_eq!(frame(1_000.0, 4_000.0).progress(), 0.25);
    assert_eq!(frame(9_000.0, 4_000.0).progress(), 1.0);
    assert_eq!(frame(1_000.0, 0.0).progress(), 0.0);
}

#[test]
fn clicking_the_button_opens_the_popup_and_again_closes_it() {
    let layout = layout(1);
    let mut bar = Toolbar::new();
    bar.set_pins(&[1]);
    let [x, y] = layout.player.centre();
    assert_eq!(bar.press(x, y, &layout), Some(ToolbarEvent::OpenPlayer));
    bar.show_player(0);
    assert!(bar.player_open());
    assert_eq!(bar.press(x, y, &layout), Some(ToolbarEvent::ClosePlayer));
    assert!(!bar.player_open());
}

#[test]
fn a_press_outside_closes_it_and_the_other_buttons_still_work() {
    let (mut bar, layout) = open_bar(2);
    assert_eq!(
        bar.press(5.0, 700.0, &layout),
        Some(ToolbarEvent::ClosePlayer)
    );
    assert!(!bar.player_open());
    bar.show_player(0);
    let [x, y] = layout.pins()[1].centre();
    assert_eq!(
        bar.press(x, y, &layout),
        Some(ToolbarEvent::OpenPopup { pin: 1 })
    );
    assert!(!bar.player_open());
    bar.show_player(0);
    let [x, y] = layout.settings.centre();
    assert_eq!(bar.press(x, y, &layout), Some(ToolbarEvent::OpenSettings));
}

#[test]
fn escape_closes_the_popup() {
    let (mut bar, layout) = open_bar(0);
    assert_eq!(bar.back(&layout), Some(ToolbarEvent::ClosePlayer));
    assert!(!bar.player_open());
    assert_eq!(bar.back(&layout), None);
}

#[test]
fn the_buttons_ask_for_their_actions() {
    let (mut bar, layout) = open_bar(0);
    let r = layout.player_rects(0.0);
    let want = [
        PlayerAction::ToggleShuffle,
        PlayerAction::Previous,
        PlayerAction::PlayPause,
        PlayerAction::Next,
        PlayerAction::CycleRepeat,
        PlayerAction::ToggleQueue,
    ];
    for (rect, action) in r.buttons.iter().zip(want) {
        let [x, y] = rect.centre();
        assert_eq!(bar.press(x, y, &layout), Some(ToolbarEvent::Player(action)));
        assert!(bar.player_open(), "a button keeps the popup open");
    }
    // The popup's own empty place takes the press without a change.
    let p = r.popup;
    assert_eq!(
        bar.press(p.x + 2.0, p.y + p.height - 2.0, &layout),
        Some(ToolbarEvent::Absorbed)
    );
}

#[test]
fn pressing_the_bar_seeks_and_dragging_follows_until_release() {
    let (mut bar, layout) = open_bar(0);
    let r = layout.player_rects(0.0);
    let y = r.bar.y + r.bar.height / 2.0;
    let seek = |event: Option<ToolbarEvent>| match event {
        Some(ToolbarEvent::Player(PlayerAction::Seek(f))) => f,
        other => panic!("not a seek: {other:?}"),
    };
    let at = |share: f32| r.bar.x + r.bar.width * share;
    assert!((seek(bar.press(at(0.25), y, &layout)) - 0.25).abs() < 1e-4);
    // A drag may leave the bar vertically and goes on.
    assert!((seek(bar.pointer(at(0.6), y + 300.0, &layout)) - 0.6).abs() < 1e-4);
    assert_eq!(seek(bar.pointer(at(1.5), y, &layout)), 1.0);
    bar.release(&layout);
    assert_eq!(bar.pointer(at(0.3), y, &layout), None);
}

#[test]
fn the_hover_of_a_button_is_kept_for_the_frame() {
    let (mut bar, layout) = open_bar(0);
    let [x, y] = layout.player_rects(0.0).buttons[2].centre();
    bar.pointer(x, y, &layout);
    assert_eq!(bar.frame(true, 0).player.unwrap().hover, Some(2));
    bar.pointer(1.0, 700.0, &layout);
    assert_eq!(bar.frame(true, 0).player.unwrap().hover, None);
}

#[test]
fn the_player_and_a_setting_popup_exclude_each_other() {
    let mut bar = Toolbar::new();
    bar.set_pins(&[1]);
    bar.show_popup(0, widget_of(RowKind::Toggle { value: false }), 0);
    assert!(bar.popup_open());
    bar.show_player(5);
    assert!(bar.player_open() && !bar.popup_open());
    // With a setting popup open, the player's button asks to switch to it.
    let layout = layout(1);
    bar.close_player();
    bar.show_popup(0, widget_of(RowKind::Toggle { value: false }), 0);
    let [x, y] = layout.player.centre();
    assert_eq!(bar.press(x, y, &layout), Some(ToolbarEvent::OpenPlayer));
    assert!(!bar.popup_open());
}

#[test]
fn the_frame_slides_fully_in_by_default() {
    assert_eq!(ToolbarFrame::default().slide, 1.0);
    assert_eq!(Toolbar::new().frame(true, 0).slide, 1.0);
}

#[test]
fn the_plate_and_buttons_are_hit_in_their_rectangles() {
    let (mut bar, layout) = open_bar(0);
    let rects = layout.player_rects(0.0);
    let b = rects.buttons[0];
    let y = b.y + 1.0;
    bar.pointer(b.x + b.width - 1.0, y, &layout);
    assert_eq!(bar.frame(true, 0).player.unwrap().hover, Some(0));
    bar.pointer(b.x + b.width + 2.0, y, &layout);
    assert_eq!(bar.frame(true, 0).player.unwrap().hover, None);
    // A press outside the plate closes the popup.
    let p = rects.popup;
    assert_eq!(
        bar.press(p.x - 1.0, p.y + 1.0, &layout),
        Some(ToolbarEvent::ClosePlayer)
    );
    assert!(!bar.player_open());
}

#[test]
fn a_held_button_is_pressed_until_release() {
    let (mut bar, layout) = open_bar(0);
    let [x, y] = layout.player_rects(0.0).buttons[1].centre();
    assert_eq!(bar.frame(true, 0).player.unwrap().pressed, None);
    bar.press(x, y, &layout);
    assert_eq!(bar.frame(true, 0).player.unwrap().pressed, Some(1));
    bar.release(&layout);
    assert_eq!(bar.frame(true, 0).player.unwrap().pressed, None);
}

#[test]
fn the_bar_knows_the_pointer_is_over_it() {
    let (mut bar, layout) = open_bar(0);
    let rects = layout.player_rects(0.0);
    let (x, y) = (rects.bar.x + 40.0, rects.bar.y + rects.bar.height / 2.0);
    bar.pointer(x, y, &layout);
    assert!(bar.frame(true, 0).player.unwrap().bar_hover);
    bar.pointer(x, y + 80.0, &layout);
    assert!(!bar.frame(true, 0).player.unwrap().bar_hover);
}

#[test]
fn the_texts_and_bar_keep_inside_the_plate() {
    let layout = layout(0);
    let r = layout.player_rects(0.0);
    assert!(r.title.x >= r.popup.x);
    assert!(r.bar.x + r.bar.width <= r.popup.x + r.popup.width + 0.01);
}

fn region(id: u32) -> AtlasRegion {
    AtlasRegion {
        texture: slam_render::textures::TextureId(id),
        origin: slam_render::hal::Origin::new(0, 0),
        size: slam_render::Extent::new(4, 4),
        uv: UvRect::FULL,
    }
}

#[test]
fn a_cover_changed_while_open_cross_fades() {
    let mut view = PlayerView::new("", &Default::default(), Theme::default());
    view.follow_cover(Some(region(1)), false);
    assert_eq!(view.cover_presence(1.0), 1.0, "shown at once on opening");
    view.anim.cover = 1.0;
    view.follow_cover(Some(region(2)), true);
    assert_eq!(view.old_cover, Some(region(1)));
    assert_eq!(view.anim.cover, 0.0);
    // The dim stays over two pictures.
    assert_eq!(view.cover_presence(0.3), 1.0);
}

#[test]
fn a_first_cover_fades_in_and_a_gone_one_fades_out() {
    let mut view = PlayerView::new("", &Default::default(), Theme::default());
    view.follow_cover(Some(region(1)), true);
    assert_eq!(view.old_cover, None);
    assert_eq!(view.anim.cover, 0.0, "it fades in");
    assert!((view.cover_presence(0.25) - 0.25).abs() < 1e-6);
    view.anim.cover = 1.0;
    view.follow_cover(None, true);
    assert_eq!(view.old_cover, Some(region(1)));
    assert!(
        (view.cover_presence(0.25) - 0.75).abs() < 1e-6,
        "it fades out"
    );
    assert_eq!(view.cover_presence(1.0), 0.0);
}

#[test]
fn opening_shows_the_cover_of_now_without_a_cross_fade() {
    let mut view = PlayerView::new("", &Default::default(), Theme::default());
    view.follow_cover(Some(region(1)), true);
    view.anim.cover = 1.0;
    // Changed while closed: the popup opening does not fade from the old one.
    view.follow_cover(Some(region(2)), false);
    assert_eq!(view.old_cover, None);
    assert_eq!(view.anim.cover, 1.0);
    assert_eq!(view.cover_presence(1.0), 1.0);
}

// ---- The two views (ADR-0232) ----

fn view_theme(player: crate::toolbar::ToolbarPlayer) -> Theme {
    Theme {
        pinned_style: crate::toolbar::PinnedStyle::Icons,
        toolbar_player: player,
        ..Theme::default()
    }
}

fn overlap(a: &Rect, b: &Rect) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width
}

#[test]
fn the_chip_is_right_of_the_pins_left_of_the_clock_and_as_wide_as_its_text() {
    use crate::toolbar::ToolbarPlayer;
    for (w, h) in [(1280.0, 720.0), (1920.0, 1080.0)] {
        let theme = view_theme(ToolbarPlayer::Button);
        let plain = ToolbarLayout::new(w, h, &theme, 2);
        let short = plain.with_player_text([60.0, 40.0]);
        let long = plain.with_player_text([900.0, 400.0]);
        assert!(short.player.width > plain.player.width, "text widens it");
        assert!(long.player.width > short.player.width, "more text, wider");
        for layout in [short, long] {
            let pins = layout.pins();
            assert!(pins[1].x + pins[1].width <= layout.player.x + 0.01);
            assert!(layout.player.x + layout.player.width <= layout.clock.x + 0.01);
            assert!(layout.player.x + layout.player.width <= layout.bar.x + layout.bar.width);
            // The chip's parts stay in its plate.
            let parts = layout.chip_parts();
            for rect in [parts.thumb, parts.bars, parts.text] {
                assert!(rect.x >= parts.plate.x - 0.01);
                assert!(rect.x + rect.width <= parts.plate.x + parts.plate.width + 0.01);
            }
        }
        // A long title does not push the chip past a limit: the bar's other items stay put.
        assert!(long.player.width < long.bar.width / 2.0);
        assert_eq!(long.clock, short.clock);
    }
}

#[test]
fn the_card_hangs_from_the_chips_right_edge() {
    let theme = view_theme(crate::toolbar::ToolbarPlayer::Button);
    let layout = ToolbarLayout::new(1280.0, 720.0, &theme, 2).with_player_text([120.0, 60.0]);
    let r = layout.player_rects(0.0);
    let chip_right = layout.player.x + layout.player.width;
    assert!((r.popup.x + r.popup.width - chip_right).abs() < 0.01);
}

#[test]
fn the_pill_is_centred_in_the_window_and_overlaps_nothing_in_both_languages() {
    use crate::toolbar::{Target, ToolbarPlayer};
    for (w, h) in [(1280.0, 720.0), (1920.0, 1080.0)] {
        let theme = view_theme(ToolbarPlayer::Pill);
        for text in [[110.0, 60.0], [900.0, 500.0]] {
            for pins in [0, 3] {
                let layout = ToolbarLayout::new(w, h, &theme, pins).with_player_text(text);
                let pill = layout.player;
                assert!(pill.width > 0.0 && layout.is_pill());
                let centre = pill.x + pill.width / 2.0;
                let (left, right) = layout.pill_room();
                // As near the window's middle as the groups leave it.
                let half = pill.width / 2.0;
                let wanted = (w / 2.0).clamp(left + half, (right - half).max(left + half));
                assert!((centre - wanted).abs() < 1.0, "{centre} in {left}..{right}");
                for item in [
                    Target::Settings,
                    Target::Home,
                    Target::Clock,
                    Target::Notifications,
                ] {
                    let rect = layout.item(item).unwrap();
                    assert!(!overlap(&pill, &rect), "{item:?} {rect:?} under {pill:?}");
                }
                for pin in layout.pins() {
                    assert!(!overlap(&pill, pin));
                }
                // The buttons and the disc sit in the plate, left to right.
                let parts = layout.pill_parts();
                assert!(parts.disc.x >= pill.x);
                assert!(parts.disc.x + parts.disc.width <= parts.text.x + 0.01);
                assert!(parts.text.x + parts.text.width <= parts.dot.x + 0.01);
                for pair in parts.buttons.windows(2) {
                    assert!(pair[0].x + pair[0].width <= pair[1].x + 0.01);
                }
                assert!(parts.buttons[3].x + parts.buttons[3].width <= pill.x + pill.width + 0.01);
            }
        }
    }
}

#[test]
fn the_pill_popup_hangs_under_the_pill_and_has_no_buttons() {
    let theme = view_theme(crate::toolbar::ToolbarPlayer::Pill);
    let layout = ToolbarLayout::new(1920.0, 1080.0, &theme, 2).with_player_text([110.0, 60.0]);
    let r = layout.player_rects(0.0);
    let pill = layout.player;
    assert!((r.popup.x + r.popup.width / 2.0 - (pill.x + pill.width / 2.0)).abs() < 1.0);
    assert!(r.popup.y >= layout.height());
    assert!(r.buttons.iter().all(|b| b.width == 0.0));
    assert!(r.disc.width > 0.0 && r.disc.x + r.disc.width <= r.title.x);
}

#[test]
fn the_pills_buttons_act_and_its_text_opens_the_popup() {
    use crate::toolbar::ToolbarPlayer;
    let theme = view_theme(ToolbarPlayer::Pill);
    let layout = ToolbarLayout::new(1280.0, 720.0, &theme, 1).with_player_text([110.0, 60.0]);
    let parts = layout.pill_parts();
    let mut bar = Toolbar::new();
    bar.set_pins(&[1]);
    let press = |bar: &mut Toolbar, rect: &Rect| {
        let [x, y] = rect.centre();
        bar.pointer(x, y, &layout);
        bar.press(x, y, &layout)
    };
    assert_eq!(
        press(&mut bar, &parts.buttons[0]),
        Some(ToolbarEvent::Player(PlayerAction::Previous))
    );
    assert_eq!(bar.frame(true, 0).pill_hover, Some(0));
    assert_eq!(
        press(&mut bar, &parts.buttons[1]),
        Some(ToolbarEvent::Player(PlayerAction::PlayPause))
    );
    assert_eq!(
        press(&mut bar, &parts.buttons[2]),
        Some(ToolbarEvent::Player(PlayerAction::Next))
    );
    assert!(
        !bar.player_open(),
        "the transport buttons do not open the popup"
    );
    // The queue button toggles its state, in the bar and in the frame.
    assert!(!bar.queue_open());
    assert_eq!(
        press(&mut bar, &parts.buttons[3]),
        Some(ToolbarEvent::Player(PlayerAction::ToggleQueue))
    );
    assert!(bar.queue_open() && bar.frame(true, 0).queue_open);
    // The text opens the popup, and the buttons still work under it.
    // (a click: the press waits for the release, so that a drag can move the pill)
    assert_eq!(press(&mut bar, &parts.text), Some(ToolbarEvent::Absorbed));
    assert_eq!(bar.release(&layout), Some(ToolbarEvent::OpenPlayer));
    bar.show_player(0);
    assert_eq!(
        press(&mut bar, &parts.buttons[1]),
        Some(ToolbarEvent::Player(PlayerAction::PlayPause))
    );
    assert!(bar.player_open());
    assert_eq!(
        press(&mut bar, &parts.text),
        Some(ToolbarEvent::ClosePlayer)
    );
    bar.pointer(1.0, 700.0, &layout);
    assert_eq!(bar.frame(true, 0).pill_hover, None);
}

#[test]
fn the_cards_queue_button_toggles_its_state() {
    let (mut bar, layout) = open_bar(0);
    let [x, y] = layout.player_rects(0.0).buttons[5].centre();
    assert!(!bar.queue_open());
    bar.press(x, y, &layout);
    assert!(bar.queue_open());
    assert!(bar.frame(true, 0).player.unwrap().queue_open);
    bar.press(x, y, &layout);
    assert!(!bar.queue_open());
}

#[test]
fn the_repeat_icon_shows_one_only_for_repeat_one() {
    use super::view::repeat_icon;
    assert_eq!(repeat_icon(Repeat::Off), icons::REPEAT);
    assert_eq!(repeat_icon(Repeat::All), icons::REPEAT);
    assert_eq!(repeat_icon(Repeat::One), icons::REPEAT_ONE);
    assert_ne!(icons::REPEAT, icons::REPEAT_ONE);
}

#[test]
fn the_disc_turns_once_in_eight_seconds_and_stays_when_paused() {
    use super::view::Disc;
    let mut disc = Disc::default();
    let ms = |t: u64| t * 1_000_000;
    disc.step(0, true, 8000.0);
    for t in (100..=2000).step_by(100) {
        disc.step(ms(t), true, 8000.0);
    }
    assert!(
        (disc.angle - std::f32::consts::FRAC_PI_2).abs() < 1e-3,
        "{}",
        disc.angle
    );
    let frozen = disc.angle;
    for t in (2100..=6000).step_by(100) {
        disc.step(ms(t), false, 8000.0);
    }
    assert_eq!(disc.angle, frozen, "paused: it stays");
    for t in (6100..=6000 + 8000).step_by(100) {
        disc.step(ms(t), true, 8000.0);
    }
    // A whole turn later it is where it was.
    let apart = (disc.angle - frozen).rem_euclid(std::f32::consts::TAU);
    assert!(
        apart < 1e-2 || std::f32::consts::TAU - apart < 1e-2,
        "{apart}"
    );
}

#[test]
fn long_titles_wrap_in_the_card_and_the_subtitle_names_the_source() {
    use crate::menu::view::Typesetter;
    use slam_text::FontRegistry;
    use std::sync::Arc;
    let registry = Arc::new(FontRegistry::with_builtin());
    let theme = Theme::default();
    let mut type_setter = Typesetter::new(Arc::clone(&registry), theme.font_weight);
    let mut view = PlayerView::new("", &Default::default(), Theme::default());
    view.source_menu = "menu music".into();
    view.lay_out(&mut type_setter, &theme, 1.0);
    let layout = ToolbarLayout::new(1280.0, 720.0, &theme, 0);
    let rects = layout.player_rects(0.0);
    let words = |title: &str, source: Option<&str>| NowPlayingText {
        key: 1,
        title: title.into(),
        artist: "Akina".into(),
        widths: [0.0; 2],
        subtitle: 0.0,
        look: [0.0, 0.5],
        model: Arc::new(PlayerSnapshot {
            source: source.map(Arc::from),
            ..PlayerSnapshot::default()
        }),
    };
    let widths = [rects.title.width, rects.artist.width, rects.title.height];
    view.follow(&mut type_setter, &theme, &words("Cat", None), widths, false);
    let one = view.title.layout.height();
    assert_eq!(view.sub.text, "Akina \u{b7} menu music");
    for long in [
        "A very long title that does not fit the width of the player card at all, not at all",
        "Очень длинное название композиции, которое никак не помещается в одну строку карточки",
    ] {
        let mut next = words(long, Some("Favourites"));
        next.key = 2;
        view.follow(&mut type_setter, &theme, &next, widths, false);
        assert!(view.title.layout.height() > one * 1.5, "wrapped: {long}");
        assert!(
            view.title.layout.width() <= widths[0] + 0.5,
            "inside the card: {long}"
        );
        assert_eq!(view.sub.text, "Akina \u{b7} Favourites");
    }
}

#[test]
fn text_widths_measure_the_title_and_the_artist() {
    use slam_text::FontRegistry;
    use std::sync::Arc;
    let registry = Arc::new(FontRegistry::with_builtin());
    let theme = Theme::default();
    let [short, artist] = player_text_widths(Arc::clone(&registry), &theme, "Cat", "Akina");
    let [long, _] = player_text_widths(registry, &theme, "A much longer title than that", "x");
    assert!(short > 0.0 && artist > 0.0 && long > short * 2.0);
}

#[test]
fn a_long_title_and_subtitle_grow_the_card_without_overlapping() {
    use crate::toolbar::ToolbarPlayer;
    let theme = view_theme(ToolbarPlayer::Button);
    let short = ToolbarLayout::new(1280.0, 720.0, &theme, 2).with_player_text([110.0, 60.0]);
    // Far wider than the card's column: both wrap onto several lines.
    let long = ToolbarLayout::new(1280.0, 720.0, &theme, 2).with_player_text([2400.0, 1800.0]);
    let (s, l) = (short.player_rects(0.0), long.player_rects(0.0));
    assert!(l.popup.height > s.popup.height, "the card grows");
    assert!(
        l.title.y + l.title.height <= l.artist.y + 0.01,
        "title above artist"
    );
    assert!(
        l.artist.y + l.artist.height <= l.bar.y + 0.01,
        "artist above the bar"
    );
    assert!(l.title.y >= l.popup.y, "inside the card");
    assert!(
        l.artist.height > s.artist.height,
        "the subtitle has its lines"
    );
    for b in l.buttons.iter().filter(|b| b.width > 0.0) {
        assert!(b.y >= l.bar.y + l.bar.height, "buttons under the bar");
    }
}

#[test]
fn a_cramped_pill_sheds_parts_and_never_steals_neighbours_clicks() {
    use crate::toolbar::ToolbarPlayer;
    let theme = view_theme(ToolbarPlayer::Pill);
    for width in [420.0, 520.0, 640.0, 800.0] {
        let layout = ToolbarLayout::new(width, 720.0, &theme, 8).with_player_text([110.0, 60.0]);
        let rect = layout.player;
        let parts = layout.pill_parts();
        for b in parts.buttons.iter().filter(|b| b.width > 0.0) {
            assert!(b.x >= rect.x - 0.01 && b.x + b.width <= rect.x + rect.width + 0.01);
        }
        // Play/pause and the queue stay while there is room for two buttons at all.
        if rect.width > 90.0 * layout.bar_scale() {
            assert!(parts.buttons[1].width > 0.0 && parts.buttons[3].width > 0.0);
        }
        let mut bar = Toolbar::new();
        for item in [Target::Settings, Target::Home] {
            let r = layout.item(item).unwrap();
            let [x, y] = r.centre();
            if !r.contains(x, y) {
                continue;
            }
            assert!(
                !matches!(bar.press(x, y, &layout), Some(ToolbarEvent::Player(_))),
                "{item:?} at {width}"
            );
        }
    }
}

// ---- Part A of ADR-0233 ----

#[test]
fn input_goes_to_what_is_under_while_the_popup_closes() {
    let (mut bar, layout) = open_bar(2);
    let popup = layout.player_rects(0.0).popup;
    let [x, y] = popup.centre();
    // Open: the popup takes the press.
    assert!(bar.press(x, y, &layout).is_some());
    bar.release(&layout);
    // Closing starts: the draw side goes on fading it, but the bar no longer has it.
    bar.close_player();
    assert!(!bar.player_open());
    assert_eq!(bar.press(x, y, &layout), None);
}

#[test]
fn the_pills_texts_are_centred_on_the_disc() {
    use crate::toolbar::ToolbarPlayer;
    let theme = view_theme(ToolbarPlayer::Pill);
    let layout = ToolbarLayout::new(W, H, &theme, 2).with_player_text([100.0, 60.0]);
    let r = layout.player_rects(0.0);
    let scale = layout.scale;
    let title_h = theme.player_title_size * scale * 1.3;
    let artist_h = theme.player_artist_size * scale * 1.3;
    // Title and artist of a line each down to the times: the block's middle is the disc's.
    let top = r.artist.y + r.artist.height - artist_h - title_h;
    let bottom = r.total.y + r.total.height;
    let middle = (top + bottom) / 2.0;
    assert!(
        (middle - r.disc.centre()[1]).abs() < 1.0,
        "{middle} {:?}",
        r.disc
    );
}

#[test]
fn the_bars_texts_keep_the_old_ones_until_the_cross_fade_is_done() {
    use crate::menu::view::Typesetter;
    use slam_text::FontRegistry;
    use std::sync::Arc;
    let registry = Arc::new(FontRegistry::with_builtin());
    let theme = Theme::default();
    let mut type_setter = Typesetter::new(registry, theme.font_weight);
    let mut view = PlayerView::new("", &Default::default(), Theme::default());
    view.lay_out(&mut type_setter, &theme, 1.0);
    let words = |key: u64, title: &str| NowPlayingText {
        key,
        title: title.into(),
        artist: "Akina".into(),
        widths: [0.0; 2],
        subtitle: 0.0,
        look: [0.0, 0.5],
        model: Default::default(),
    };
    let widths = [200.0, 100.0, 40.0];
    view.follow(&mut type_setter, &theme, &words(1, "First"), widths, false);
    view.step_chip(None, 0, &theme);
    assert!(
        !view.has_old_chip,
        "the first track has nothing to fade from"
    );
    view.follow(&mut type_setter, &theme, &words(2, "Second"), widths, false);
    assert!(view.has_old_chip);
    assert_eq!(view.old_chip_title.text, "First");
    assert_eq!(view.chip_title.text, "Second");
    let ms = |n: u64| n * 1_000_000;
    view.step_chip(None, ms(8), &theme);
    view.step_chip(None, ms(100), &theme);
    assert!(view.has_old_chip && view.chip_swap > 0.0 && view.chip_swap < 1.0);
    for t in (108..=400).step_by(8) {
        view.step_chip(None, ms(t), &theme);
    }
    assert!(!view.has_old_chip && view.chip_swap == 1.0);
}

#[test]
fn the_bars_cover_cross_fades_while_the_disc_keeps_its_angle() {
    let theme = Theme::default();
    let mut view = PlayerView::new("", &Default::default(), Theme::default());
    let ms = |n: u64| n * 1_000_000;
    view.step_chip(Some(region(1)), 0, &theme);
    assert_eq!((view.chip_old_cover, view.chip_cover_mix), (None, 1.0));
    view.disc.step(ms(10), true, 8000.0);
    let angle = view.disc.angle;
    view.step_chip(Some(region(2)), ms(16), &theme);
    assert_eq!(view.chip_old_cover, Some(region(1)));
    assert!(view.chip_cover_mix < 0.1);
    assert_eq!(view.disc.angle, angle);
    view.step_chip(Some(region(2)), ms(150), &theme);
    assert!(view.chip_cover_mix > 0.0 && view.chip_cover_mix < 1.0);
    for t in (158..=500).step_by(8) {
        view.step_chip(Some(region(2)), ms(t), &theme);
    }
    assert_eq!((view.chip_cover_mix, view.chip_old_cover), (1.0, None));
}

#[test]
fn player_buttons_light_in_120_ms_and_shrink_to_94_percent_when_pressed() {
    let theme = Theme::default();
    assert_eq!(
        (theme.player_hover_ms, theme.player_press_scale),
        (120.0, 0.94)
    );
    // Off: no scaling motion at all.
    let reduced = theme.with_animations(crate::theme::Animations::Reduced, 1.0);
    assert_eq!(reduced.player_press_scale, 1.0);
}

#[test]
fn a_held_pill_button_is_reported_until_release() {
    use crate::toolbar::ToolbarPlayer;
    let theme = view_theme(ToolbarPlayer::Pill);
    let layout = ToolbarLayout::new(W, H, &theme, 2).with_player_text([100.0, 60.0]);
    let mut bar = Toolbar::new();
    let [x, y] = layout.pill_parts().buttons[1].centre();
    bar.press(x, y, &layout);
    assert_eq!(bar.frame(true, 0).pill_pressed, Some(1));
    bar.release(&layout);
    assert_eq!(bar.frame(true, 0).pill_pressed, None);
}

fn pill_layout(w: f32, pins: usize, look: [f32; 2]) -> ToolbarLayout {
    ToolbarLayout::new(
        w,
        720.0,
        &view_theme(crate::toolbar::ToolbarPlayer::Pill),
        pins,
    )
    .with_player_look(look)
    .with_player_text([110.0, 60.0])
}

#[test]
fn the_pills_position_is_a_share_of_the_room_between_the_groups() {
    use crate::toolbar::Target;
    for pins in [0, 3] {
        let middle = pill_layout(1280.0, pins, [1.0, 0.5]);
        let (left, right) = middle.pill_room();
        let pill = middle.player;
        assert!((pill.x + pill.width / 2.0 - 640.0).abs() < 0.01);
        let start = pill_layout(1280.0, pins, [1.0, 0.0]).player;
        let end = pill_layout(1280.0, pins, [1.0, 1.0]).player;
        assert!((start.x - left).abs() < 0.01);
        assert!((end.x + end.width - right).abs() < 0.01);
        // Wherever it stands, the pill is clear of the groups.
        for share in [0.0, 0.2, 0.5, 0.9, 1.0, 2.0, -1.0] {
            let layout = pill_layout(1280.0, pins, [1.0, share]);
            for item in [
                Target::Settings,
                Target::Home,
                Target::Clock,
                Target::Notifications,
            ] {
                assert!(
                    !overlap(&layout.player, &layout.item(item).unwrap()),
                    "{share} over {item:?}"
                );
            }
            for pin in layout.pins() {
                assert!(!overlap(&layout.player, pin), "{share} over a pin");
            }
        }
        // A position maps back from where the pill's left edge is.
        for share in [0.0, 0.3, 0.75, 1.0] {
            let layout = pill_layout(1280.0, pins, [1.0, share]);
            assert!((layout.pill_position_at(layout.player.x) - share).abs() < 1e-3);
        }
        assert_eq!(middle.pill_position_at(-1000.0), 0.0);
        assert_eq!(middle.pill_position_at(5000.0), 1.0);
    }
}

#[test]
fn a_click_on_the_pill_opens_the_popup_and_a_plain_drag_does_nothing() {
    use crate::toolbar::ToolbarEvent;
    let layout = pill_layout(1280.0, 2, [1.0, 0.5]);
    let parts = layout.pill_parts();
    let [x, y] = parts.text.centre();
    // A click, even with a small tremor: it opens the popup on release.
    let mut bar = Toolbar::new();
    assert_eq!(bar.press(x, y, &layout), Some(ToolbarEvent::Absorbed));
    assert_eq!(bar.pointer(x + 2.0, y, &layout), None);
    assert!(bar.frame(true, 0).player_pressed, "the plate is held down");
    assert_eq!(bar.release(&layout), Some(ToolbarEvent::OpenPlayer));
    assert!(!bar.frame(true, 0).player_pressed);
    // A drag past the threshold does nothing: the pill moves with Ctrl only (ADR-0235).
    assert_eq!(bar.press(x, y, &layout), Some(ToolbarEvent::Absorbed));
    assert_eq!(bar.pointer(x - 60.0, y, &layout), None);
    assert!(
        !bar.frame(true, 0).player_pressed,
        "a drag lets the plate up"
    );
    assert_eq!(bar.pointer(5000.0, y, &layout), None);
    assert_eq!(bar.release(&layout), None);
    assert!(!bar.player_open(), "a drag does not open the popup");
    // Over a button the press is the button's, not a grab.
    let [bx, by] = parts.buttons[1].centre();
    assert!(matches!(
        bar.press(bx, by, &layout),
        Some(ToolbarEvent::Player(PlayerAction::PlayPause))
    ));
}

#[test]
fn the_player_scale_sizes_the_pill_and_the_chip_within_the_bar() {
    for player in [
        crate::toolbar::ToolbarPlayer::Pill,
        crate::toolbar::ToolbarPlayer::Button,
    ] {
        let theme = view_theme(player);
        let at = |scale: f32| {
            ToolbarLayout::new(1920.0, 1080.0, &theme, 1)
                .with_player_look([scale, 0.5])
                .with_player_text([110.0, 60.0])
        };
        let (small, normal, big) = (at(0.75), at(1.0), at(1.5));
        assert!(small.player.width < normal.player.width, "{player:?}");
        assert!(normal.player.width < big.player.width, "{player:?}");
        let plate = |layout: &ToolbarLayout| {
            if layout.is_pill() {
                layout.pill_parts().plate
            } else {
                layout.chip_parts().plate
            }
        };
        assert!(plate(&small).height < plate(&normal).height);
        // The plate grows with the scale but stays within the bar's height.
        assert!(plate(&big).height <= big.bar.height + 0.01);
        assert!(plate(&big).y >= big.bar.y - 0.01);
        assert!(plate(&big).height >= plate(&normal).height);
        // Still clear of the neighbours, and all of it in the window.
        assert!(!overlap(&big.player, &big.clock) && !overlap(&big.player, &big.settings));
        assert!(big.player.x + big.player.width <= 1920.0);
    }
    // Without a look, the theme's own multiplier is used.
    let theme = crate::theme::Theme {
        toolbar_player_scale: 1.4,
        ..view_theme(crate::toolbar::ToolbarPlayer::Pill)
    };
    let plain = ToolbarLayout::new(1920.0, 1080.0, &theme, 1).with_player_text([110.0, 60.0]);
    let set = ToolbarLayout::new(1920.0, 1080.0, &theme, 1)
        .with_player_look([0.0, 0.5])
        .with_player_text([110.0, 60.0]);
    assert_eq!(plain.player, set.player);
    assert_eq!(set.player_scale(), 1.4);
}

#[test]
fn a_player_that_is_off_has_no_room_and_no_hit_area() {
    use crate::toolbar::{Target, ToolbarPlayer};
    let on = ToolbarLayout::new(1280.0, 720.0, &view_theme(ToolbarPlayer::Button), 1);
    let off = ToolbarLayout::new(1280.0, 720.0, &view_theme(ToolbarPlayer::Off), 1)
        .with_player_text([110.0, 60.0]);
    assert!(off.player_off() && !off.is_pill());
    assert_eq!(off.item(Target::Player), None);
    assert_eq!(off.player.width, 0.0);
    let [x, y] = off.player.centre();
    assert_ne!(off.target_at(x, y), Some(Target::Player));
    // The clock and the notifications take the room it had.
    assert!(off.clock.x >= on.clock.x);
    let mut bar = Toolbar::new();
    assert_eq!(
        bar.press(x, y, &off).map(|e| e == ToolbarEvent::OpenPlayer),
        Some(false)
    );
}

#[test]
fn a_long_title_and_subtitle_grow_the_popup_down_instead_of_out_of_its_top() {
    use crate::toolbar::ToolbarPlayer;
    let (title, artist) = (
        "Очень длинное название композиции, которое не помещается в карточку",
        "Исполнитель с длинным именем и ещё одним очень длинным подзаголовком",
    );
    let registry = std::sync::Arc::new(slam_text::FontRegistry::with_builtin());
    for player in [ToolbarPlayer::Pill, ToolbarPlayer::Button] {
        let theme = view_theme(player);
        let widths = crate::toolbar::player_text_widths(registry.clone(), &theme, title, artist);
        let short = ToolbarLayout::new(1920.0, 1080.0, &theme, 2).with_player_text([60.0, 40.0]);
        let long = ToolbarLayout::new(1920.0, 1080.0, &theme, 2).with_player_text(widths);
        let (a, b) = (short.player_rects(0.0), long.player_rects(0.0));
        assert!(
            b.popup.height > a.popup.height,
            "{player:?}: the window grew"
        );
        assert_eq!(a.popup.y, b.popup.y, "downward, not up");
        // All the text rooms and the bar are inside the popup, below its top padding.
        let top = b.popup.y + long.theme.player_pad * long.scale - 0.5;
        for rect in [b.artist, b.bar, b.elapsed] {
            assert!(rect.y >= top, "{player:?} {rect:?} above {top}");
            assert!(rect.y + rect.height <= b.popup.y + b.popup.height + 0.01);
        }
        // The title's last line stands where the room's bottom is, and its first line of
        // three is under the top padding.
        let title_h = long.theme.player_title_size * long.scale * 1.3;
        assert!(b.title.y + b.title.height - 3.0 * title_h >= top - 0.5 * title_h);
    }
}

#[test]
fn the_title_wraps_before_the_header_add_button_in_both_views() {
    use crate::toolbar::ToolbarPlayer;
    for player in [ToolbarPlayer::Button, ToolbarPlayer::Pill] {
        let theme = view_theme(player);
        for (w, h) in [(1920.0, 1080.0), (960.0, 540.0)] {
            let layout = ToolbarLayout::new(w, h, &theme, 2).with_player_text([380.0, 80.0]);
            let title = layout.player_rects(0.0).title;
            let plus = layout.header_add();
            assert!(title.x + title.width + layout.scale <= plus.x);
        }
    }
}

#[test]
fn the_cards_artist_sits_under_the_title_and_clear_of_the_bar() {
    use crate::toolbar::ToolbarPlayer;
    let theme = view_theme(ToolbarPlayer::Button);
    // One, two and three lines of title.
    for width in [100.0, 450.0, 2400.0] {
        let layout = ToolbarLayout::new(W, H, &theme, 2).with_player_text([width, 60.0]);
        let r = layout.player_rects(0.0);
        let scale = layout.scale;
        assert!(
            (r.title.y + r.title.height - r.artist.y).abs() < 0.01,
            "{width}"
        );
        assert!(r.bar.y - (r.artist.y + r.artist.height) >= 5.0 * scale - 0.01);
        assert!(r.title.y >= r.popup.y, "{width}");
    }
    // With room to spare the bar stands further off and the card is no taller.
    let layout = ToolbarLayout::new(W, H, &theme, 2).with_player_text([100.0, 60.0]);
    let r = layout.player_rects(0.0);
    assert!(r.bar.y - (r.artist.y + r.artist.height) > 7.0 * layout.scale);
    assert_eq!(r.popup.height, theme.player_height * layout.scale);
}

/// The pill is as wide as what stands in it: the popup's longer subtitle (artist, dot and
/// source) leaves no hole before the beat dot, and grows the popup only.
#[test]
fn the_pill_holds_its_texts_without_a_hole() {
    let theme = view_theme(crate::toolbar::ToolbarPlayer::Pill);
    let texts = [80.0, 90.0];
    for (w, h) in [(1920.0, 1080.0), (1280.0, 720.0)] {
        let plain = ToolbarLayout::new(w, h, &theme, 2).with_player_text(texts);
        let layout = plain.with_player_subtitle(2400.0);
        assert_eq!(layout.pill_parts(), plain.pill_parts());
        assert!(layout.player_rects(0.0).artist.height > plain.player_rects(0.0).artist.height);
        let bar = layout.player_bar_scale();
        let room = layout.pill_parts().text.width;
        let shown = (texts[0] + super::layout::design::GAP + texts[1]) * bar;
        assert!(room >= shown, "{room} holds {shown}");
        assert!(room <= shown + 10.0 * bar, "{room} for {shown}");
        // "Nothing is playing" is a line alone.
        let nothing = layout.with_player_text([0.0, 110.0]).pill_parts();
        assert!(nothing.text.width >= 110.0 * bar);
        assert!(nothing.text.width <= 120.0 * bar);
    }
}

/// By default the pill is in the middle of the window, whatever the groups beside it take.
#[test]
fn the_pill_stands_in_the_middle_of_the_window() {
    for (width, scale) in [(1920.0, 0.8), (1920.0, 1.5), (1280.0, 1.0)] {
        let theme = view_theme(crate::toolbar::ToolbarPlayer::Pill).with_ui_scale(scale);
        let layout = ToolbarLayout::new(width, width * 9.0 / 16.0, &theme, 0)
            .with_player_text([80.0, 90.0])
            .with_player_look([1.0, 0.5]);
        let middle = layout.player.x + layout.player.width / 2.0;
        assert!((middle - width / 2.0).abs() < 0.5, "{middle} of {width}");
    }
}
