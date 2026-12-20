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
fn play_click_fills_before_it_asks_to_leave() {
    let mut menu = menu(MenuStyle::Slam);
    open(&mut menu);
    let (x, y) = centre_of(&menu, MenuItem::Play, 2000);
    assert_eq!(
        press(&mut menu, MenuInput::PointerPress { x, y }, 2000),
        None
    );
    assert_eq!(menu.take_action(2100 * MS), None);
    let progress = menu
        .snapshot(&layout(), 2100 * MS)
        .play_press
        .expect("press animation");
    assert!(progress > 0.0 && progress < 1.0);
    assert_eq!(menu.take_action(2300 * MS), Some(MenuAction::Play));
    assert_eq!(menu.take_action(2400 * MS), None);
}

#[test]
fn continue_hit_area_matches_the_scaled_card_and_is_hidden_when_closed() {
    let mut menu = menu(MenuStyle::Slam);
    menu.set_resume_size(Some(MenuResumeSize(100.0)));
    assert!(menu.snapshot(&layout(), 0).resume.is_none());
    open(&mut menu);
    for (width, height, factor) in [
        (1920.0, 1080.0, 1.0),
        (960.0, 540.0, 1.5),
        (600.0, 800.0, 1.5),
    ] {
        let layout = MenuLayout::new(width, height, &Theme::default().with_ui_scale(factor));
        let rect = menu.snapshot(&layout, 2000 * MS).resume.unwrap();
        assert!(rect.x >= 0.0 && rect.x + rect.width <= width);
        assert!(rect.y >= height * 0.58 && rect.y + rect.height <= height);
        let [x, y] = rect.centre();
        assert_eq!(
            menu.input(MenuInput::PointerPress { x, y }, &layout, 2000 * MS),
            Some(MenuAction::Continue)
        );
    }
    menu.set_style(MenuStyle::Stable);
    assert!(menu.snapshot(&layout(), 2000 * MS).resume.is_none());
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
    assert!(menu.snapshot(&layout(), 2300 * MS).exit_hold.is_some());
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
