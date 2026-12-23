use super::*;

const MS: u64 = 1_000_000;

fn layout() -> MenuLayout {
    MenuLayout::new(1280.0, 720.0, &Theme::default())
}

fn menu(style: MenuStyle) -> MainMenu {
    let mut menu = MainMenu::new();
    menu.set_style(style);
    menu
}

fn press(menu: &mut MainMenu, input: MenuInput, now_ms: u64) -> Option<MenuAction> {
    menu.input(input, &layout(), now_ms * MS)
}

/// Opens the buttons by clicking the logo alone at time 0.
fn open(menu: &mut MainMenu) {
    let [x, y] = menu.snapshot(&layout(), 0).logo_centre;
    press(menu, MenuInput::PointerPress { x, y }, 0);
    assert!(menu.is_open());
}

fn centre_of(menu: &MainMenu, item: MenuItem, now_ms: u64) -> (f32, f32) {
    let index = MenuItem::ALL.iter().position(|i| *i == item).unwrap();
    let [x, y] = menu.snapshot(&layout(), now_ms * MS).buttons[index]
        .rect
        .centre();
    (x, y)
}

#[test]
fn enter_plays_and_keys_open_the_buttons() {
    for style in [MenuStyle::Slam, MenuStyle::Stable] {
        let mut menu = menu(style);
        assert!(!menu.is_open());
        assert_eq!(
            press(&mut menu, MenuInput::Activate, 0),
            Some(MenuAction::Play)
        );
        assert!(!menu.is_open());
        press(&mut menu, MenuInput::Up, 10);
        assert!(menu.is_open());
        assert_eq!(menu.take_cue(), Some(MenuCue::Open));
    }
}

#[test]
fn hotkeys_open_then_act() {
    let mut menu = menu(MenuStyle::Slam);
    let key = |item| MenuInput::Hotkey(item);
    assert_eq!(press(&mut menu, key(MenuItem::Exit), 0), None);
    assert!(!menu.is_open(), "only play opens the buttons");
    assert_eq!(press(&mut menu, key(MenuItem::Play), 10), None);
    assert!(menu.is_open());
    assert_eq!(
        press(&mut menu, key(MenuItem::Play), 20),
        Some(MenuAction::Play)
    );
    assert_eq!(
        press(&mut menu, key(MenuItem::Settings), 30),
        Some(MenuAction::Settings)
    );
}

#[test]
fn back_closes_then_exits() {
    let mut menu = menu(MenuStyle::Slam);
    press(&mut menu, MenuInput::Down, 0);
    menu.take_cue();
    assert_eq!(press(&mut menu, MenuInput::Back, 100), None);
    assert!(!menu.is_open());
    assert_eq!(menu.take_cue(), Some(MenuCue::Close));
    assert_eq!(
        press(&mut menu, MenuInput::Back, 200),
        Some(MenuAction::Exit)
    );
}

#[test]
fn keys_open_the_buttons_and_walk_them() {
    for style in [MenuStyle::Slam, MenuStyle::Stable] {
        let mut menu = menu(style);
        press(&mut menu, MenuInput::Down, 0);
        assert!(menu.is_open(), "the first key opens the buttons");
        assert_eq!(menu.selected(), MenuItem::Settings);
        press(&mut menu, MenuInput::Down, 10);
        if style == MenuStyle::Slam {
            assert_eq!(menu.selected(), MenuItem::Skins);
            press(&mut menu, MenuInput::Down, 15);
        }
        assert_eq!(menu.selected(), MenuItem::Exit);
        press(&mut menu, MenuInput::Down, 20);
        assert_eq!(menu.selected(), MenuItem::Play);
        press(&mut menu, MenuInput::Up, 30);
        assert_eq!(menu.selected(), MenuItem::Exit);
        assert_eq!(
            press(&mut menu, MenuInput::Activate, 40),
            Some(MenuAction::Exit)
        );
    }
}

#[test]
fn clicking_the_logo_opens_then_plays() {
    for style in [MenuStyle::Slam, MenuStyle::Stable] {
        let mut menu = menu(style);
        let [x, y] = menu.snapshot(&layout(), 0).logo_centre;
        assert_eq!(press(&mut menu, MenuInput::PointerPress { x, y }, 0), None);
        assert!(menu.is_open());
        let [x, y] = menu.snapshot(&layout(), 2000 * MS).logo_centre;
        assert_eq!(
            press(&mut menu, MenuInput::PointerPress { x, y }, 2000),
            Some(MenuAction::Play)
        );
    }
}

#[test]
fn the_logo_moves_aside_and_the_buttons_come_out() {
    let mut slam = menu(MenuStyle::Slam);
    let alone = slam.snapshot(&layout(), 0);

    assert_eq!(alone.logo_centre, [640.0, 360.0]);
    assert!(alone.buttons.iter().all(|b| b.alpha == 0.0));
    open(&mut slam);
    let out = slam.snapshot(&layout(), 2000 * MS);
    assert!(out.logo_size < alone.logo_size * 0.6);
    assert!(out.bar_alpha == 1.0 && out.buttons.iter().all(|b| b.alpha == 1.0));
    let [settings, play, exit] = [1, 0, 2].map(|i| out.buttons[i].rect);
    assert!(settings.x + settings.width < out.logo_centre[0]);
    assert!(play.x > out.logo_centre[0] && exit.x >= play.x + play.width - 0.01);

    let mut stable = menu(MenuStyle::Stable);
    open(&mut stable);
    let out = stable.snapshot(&layout(), 2000 * MS);
    assert!(out.logo_centre[0] < 640.0);
    assert_eq!(out.logo_size, layout().logo_alone_in(MenuStyle::Stable).1);
    let rects = out.buttons[..3].iter().map(|b| b.rect).collect::<Vec<_>>();
    assert_eq!(out.buttons[3].alpha, 0.0);
    assert!(
        rects[0].y < rects[1].y && rects[1].y < rects[2].y,
        "a column"
    );
    assert!(
        rects
            .iter()
            .all(|r| r.x + r.width > out.logo_centre[0] + out.logo_size / 2.0)
    );
}

#[test]
fn hovering_a_button_selects_it_and_pressing_activates() {
    for style in [MenuStyle::Slam, MenuStyle::Stable] {
        let mut menu = menu(style);
        open(&mut menu);
        let (x, y) = centre_of(&menu, MenuItem::Exit, 2000);
        press(&mut menu, MenuInput::PointerMove { x, y }, 2000);
        assert_eq!(menu.selected(), MenuItem::Exit, "{style:?}");
        let (x, y) = centre_of(&menu, MenuItem::Settings, 3000);
        assert_eq!(
            press(&mut menu, MenuInput::PointerPress { x, y }, 3000),
            Some(MenuAction::Settings),
            "{style:?}"
        );
    }
}

#[test]
fn a_hovered_lazer_button_widens() {
    let mut menu = menu(MenuStyle::Slam);
    open(&mut menu);
    let before = menu.snapshot(&layout(), 2000 * MS).buttons[0].rect.width;
    let (x, y) = centre_of(&menu, MenuItem::Play, 2000);
    press(&mut menu, MenuInput::PointerMove { x, y }, 2000);
    let after = menu.snapshot(&layout(), 3000 * MS).buttons[0].rect.width;
    assert!((after / before - HOVER_WIDTH).abs() < 1e-3);
}

#[test]
fn the_stable_column_closes_when_left_alone() {
    let mut menu = menu(MenuStyle::Stable);
    open(&mut menu);
    menu.tick(5000 * MS, &LogoAudio::default(), true);
    assert!(menu.is_open());
    menu.tick(6100 * MS, &LogoAudio::default(), true);
    assert!(!menu.is_open());
    let mut slam = self::menu(MenuStyle::Slam);
    open(&mut slam);
    slam.tick(60_000 * MS, &LogoAudio::default(), true);
    assert!(slam.is_open(), "the slam bar stays");
}

#[test]
fn closed_buttons_do_not_take_the_pointer() {
    let mut menu = menu(MenuStyle::Slam);
    open(&mut menu);
    let (x, y) = centre_of(&menu, MenuItem::Exit, 2000);
    press(&mut menu, MenuInput::Back, 2000);
    assert_eq!(
        press(&mut menu, MenuInput::PointerPress { x, y }, 4000),
        None
    );
}

#[test]
fn a3_buttons_fit_at_narrow_sizes_and_skins_is_clickable() {
    for (width, height) in [
        (1920.0, 1080.0),
        (960.0, 540.0),
        (800.0, 600.0),
        (600.0, 800.0),
    ] {
        let layout = MenuLayout::new(width, height, &Theme::default().with_ui_scale(1.5));
        let mut menu = MainMenu::new();
        let [x, y] = menu.snapshot(&layout, 0).logo_centre;
        menu.input(MenuInput::PointerPress { x, y }, &layout, 0);
        let snapshot = menu.snapshot(&layout, 2000 * MS);
        for b in &snapshot.buttons {
            assert!(b.rect.x >= 0.0 && b.rect.x + b.rect.width <= width);
            assert!(b.rect.y >= 0.0 && b.rect.y + b.rect.height <= height);
        }
        assert!(snapshot.buttons[0].rect.width > snapshot.buttons[3].rect.width);
        let [x, y] = snapshot.buttons[0].rect.centre();
        menu.input(MenuInput::PointerMove { x, y }, &layout, 2000 * MS);
        let snapshot = menu.snapshot(&layout, 2500 * MS);
        assert!(
            snapshot
                .buttons
                .iter()
                .all(|b| b.rect.x + b.rect.width <= width)
        );
        let [x, y] = snapshot.buttons[3].rect.centre();
        assert_eq!(
            menu.input(MenuInput::PointerPress { x, y }, &layout, 2600 * MS),
            Some(MenuAction::Skins)
        );
    }
}

#[test]
fn play_click_starts_navigation_with_a_short_press_animation() {
    let mut menu = menu(MenuStyle::Slam);
    open(&mut menu);
    let (x, y) = centre_of(&menu, MenuItem::Play, 2000);
    assert_eq!(
        press(&mut menu, MenuInput::PointerPress { x, y }, 2000),
        Some(MenuAction::Play)
    );
    assert_eq!(menu.take_action(2100 * MS), None);
    let progress = menu
        .snapshot(&layout(), 2100 * MS)
        .play_press
        .expect("press animation");
    assert!(progress > 0.0 && progress < 1.0);
    assert!(menu.snapshot(&layout(), 2300 * MS).play_press.is_none());
    assert_eq!(menu.take_action(2400 * MS), None);
}

#[test]
fn escape_hold_confirms_only_after_its_duration_and_cancel_stays_in_menu() {
    let mut menu = MainMenu::new();
    menu.set_hold_ns(1000 * MS);
    open(&mut menu);
    assert_eq!(
        press(&mut menu, MenuInput::Escape { down: true }, 2000),
        None
    );
    let opacity_at = |ms| menu.snapshot(&layout(), ms * MS).exit_hold.unwrap().opacity;
    assert_eq!(opacity_at(2000), 0.0);
    assert!(opacity_at(2050) > 0.0 && opacity_at(2050) < opacity_at(2125));
    assert!(opacity_at(2125) < 1.0);
    assert_eq!(opacity_at(2300), 1.0);
    assert_eq!(menu.take_action(2900 * MS), None);
    // Repeated key-down must not restart the timer.
    press(&mut menu, MenuInput::Escape { down: true }, 2900);
    assert_eq!(menu.take_action(3000 * MS), Some(MenuAction::Exit));
    assert_eq!(menu.take_action(3100 * MS), None);
    assert!(menu.snapshot(&layout(), 3100 * MS).exit_hold.is_none());
    press(&mut menu, MenuInput::Escape { down: true }, 3200);
    assert_eq!(
        press(&mut menu, MenuInput::Escape { down: false }, 3300),
        None
    );
    assert!(!menu.is_open());
    press(&mut menu, MenuInput::Escape { down: true }, 3400);
    menu.cancel_exit_hold();
    assert_eq!(menu.take_action(5000 * MS), None);
    assert_eq!(
        press(&mut menu, MenuInput::Escape { down: false }, 5000),
        None
    );
    assert!(!menu.is_open());
}

#[test]
fn escape_hold_runs_even_with_the_animations_off() {
    let mut menu = MainMenu::new();
    menu.set_motion(&Theme::default().with_animations(crate::theme::Animations::Off, 1.0));
    menu.set_hold_ns(500 * MS);
    press(&mut menu, MenuInput::Escape { down: true }, 0);
    assert_eq!(menu.snapshot(&layout(), 0).exit_hold.unwrap().opacity, 1.0);
    assert_eq!(menu.take_action(499 * MS), None);
    assert_eq!(
        press(&mut menu, MenuInput::Escape { down: false }, 500),
        Some(MenuAction::Exit)
    );
}

#[test]
fn reduced_menu_fades_without_springing_the_buttons() {
    let mut menu = MainMenu::new();
    menu.set_motion(&Theme::default().with_animations(Animations::Reduced, 1.0));
    open(&mut menu);
    let start = menu.snapshot(&layout(), 0);
    let end = menu.snapshot(&layout(), 2000 * MS);
    assert_eq!(start.logo_centre, end.logo_centre);
    assert_eq!(start.buttons[0].rect, end.buttons[0].rect);
    assert!(start.bar_alpha < end.bar_alpha);
    let (x, y) = centre_of(&menu, MenuItem::Play, 2000);
    press(&mut menu, MenuInput::PointerMove { x, y }, 2000);
    assert_eq!(
        menu.snapshot(&layout(), 3000 * MS).buttons[0].rect,
        end.buttons[0].rect
    );
}

#[test]
fn the_links_take_turns_and_hold_under_the_pointer() {
    let theme = Theme::default();
    let period = theme.menu_links_period_ms as u64;
    let audio = LogoAudio::default();
    let mut menu = menu(MenuStyle::Slam);
    let shown = |menu: &MainMenu, ms: u64| menu.snapshot(&layout(), ms * MS).links.unwrap();
    menu.tick(0, &audio, false);
    menu.tick((period - 1) * MS, &audio, false);
    assert_eq!(shown(&menu, period - 1).shown, MenuLink::Site);
    menu.tick(period * MS, &audio, false);
    let turned = shown(&menu, period);
    assert_eq!(
        (turned.shown, turned.from),
        (MenuLink::Github, MenuLink::Site)
    );
    assert_eq!(turned.turn, 0.0);
    assert_eq!(shown(&menu, period + 1000).turn, 1.0);
    // Pointed at: it lifts and stays.
    let [x, y] = layout().links.centre();
    press(&mut menu, MenuInput::PointerMove { x, y }, period + 1000);
    assert!(menu.links_hovered());
    for k in 1..=4 {
        menu.tick((period + 1000 + k * period) * MS, &audio, false);
    }
    let held = shown(&menu, 6 * period);
    assert_eq!(held.shown, MenuLink::Github);
    assert!(held.rect.y < layout().links.y, "lifted");
    // Left, it has a whole turn again.
    press(
        &mut menu,
        MenuInput::PointerMove { x: 600.0, y: 100.0 },
        6 * period,
    );
    menu.tick((6 * period + period / 2) * MS, &audio, false);
    assert_eq!(shown(&menu, 7 * period).shown, MenuLink::Github);
}

#[test]
fn a_click_opens_the_link_shown_and_the_wheel_and_dots_change_it() {
    let tile = layout().links;
    let mut menu = menu(MenuStyle::Slam);
    let [x, y] = tile.centre();
    assert_eq!(
        press(&mut menu, MenuInput::PointerPress { x, y }, 0),
        Some(MenuAction::Link(MenuLink::Site))
    );
    assert!(!menu.is_open(), "the click is the tile's");
    // The wheel only over it.
    press(&mut menu, MenuInput::Wheel { notches: 1.0 }, 1);
    assert_eq!(
        menu.snapshot(&layout(), MS).links.unwrap().shown,
        MenuLink::Site
    );
    press(&mut menu, MenuInput::PointerMove { x, y }, 2);
    press(&mut menu, MenuInput::Wheel { notches: 0.5 }, 3);
    press(&mut menu, MenuInput::Wheel { notches: 0.5 }, 4);
    assert_eq!(
        menu.snapshot(&layout(), 4 * MS).links.unwrap().shown,
        MenuLink::Github
    );
    assert_eq!(
        press(&mut menu, MenuInput::PointerPress { x, y }, 5),
        Some(MenuAction::Link(MenuLink::Github))
    );
    let [x, y] = links::dot_cell(&tile, 0).centre();
    assert_eq!(press(&mut menu, MenuInput::PointerPress { x, y }, 6), None);
    assert_eq!(
        menu.snapshot(&layout(), 6 * MS).links.unwrap().shown,
        MenuLink::Site
    );
}

#[test]
fn off_there_is_no_tile_and_it_keeps_clear_of_the_edges_and_the_hint() {
    let mut menu = menu(MenuStyle::Slam);
    menu.set_links(false);
    let [x, y] = layout().links.centre();
    assert!(menu.snapshot(&layout(), 0).links.is_none());
    assert_ne!(
        press(&mut menu, MenuInput::PointerPress { x, y }, 0),
        Some(MenuAction::Link(MenuLink::Site))
    );
    for (w, h) in [(1024.0, 768.0), (800.0, 600.0), (1920.0, 1080.0)] {
        for ui in [0.8, 1.0, 1.5] {
            let theme = Theme::default().with_ui_scale(ui);
            let tile = MenuLayout::new(w, h, &theme).links;
            assert!(tile.x > 0.0 && tile.y + tile.height < h, "{w} {h} {ui}");
            assert!(tile.x + tile.width < w * 0.4, "{w} {h} {ui}: {tile:?}");
        }
    }
}
