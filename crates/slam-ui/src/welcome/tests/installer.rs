//! The installer's frame (ADR-0284).

use super::*;

const WIDTH: f32 = 920.0;
const HEIGHT: f32 = 580.0;
/// Where the footer's buttons begin.
const FOOT: f32 = 516.0;

fn base(step: usize, blocks: Vec<Block>) -> Page {
    Page {
        step,
        steps: ["Язык", "Документы", "Папка и ярлыки", "Установка"]
            .map(String::from)
            .into(),
        frame: Frame::Installer,
        closable: true,
        action: Action::Primary,
        subtitle: "Установка".into(),
        again: "Версия 0.2.0-alpha".into(),
        title: "Конфиденциальность и пользовательское соглашение".into(),
        lead: "Пара шагов, и можно играть. Права администратора не нужны.".into(),
        blocks,
        skip: String::new(),
        back: "Назад".into(),
        next: "Дальше".into(),
    }
}

fn option(id: Id, selected: bool) -> Choice {
    Choice {
        id,
        mark: Mark::Text("RU".into()),
        title: "Переустановить поверх имеющейся копии".into(),
        note: "Поставить файлы и ярлыки заново, если что-то сломалось".into(),
        badge: Badge::New("новая версия".into()),
        selected,
        enabled: true,
    }
}

fn toggle(id: Id) -> Setting {
    Setting {
        id,
        label: "Мощная видеокарта".into(),
        note: "Нашли две видеокарты: игра запустится на NVIDIA".into(),
        value: Value::Toggle(true),
    }
}

fn path(state: PathState) -> Block {
    Block::Path(PathField {
        text: "/home/player/.local/share/slam/app/a-very-long-folder-name/and-another-one".into(),
        state,
        button: (state != PathState::Shown).then(|| (2, "Выбрать".into())),
    })
}

fn screens() -> Vec<Page> {
    let status = || {
        Block::Status(Status {
            badge: Badge::Good("подходит".into()),
            text: "Нужно 60 МБ, свободно 234 ГБ".into(),
        })
    };
    let mut pages = vec![
        base(
            0,
            vec![
                Block::Caption("Язык".into(), Badge::None),
                Block::Options(vec![option(10, true), option(11, false)]),
            ],
        ),
        base(
            1,
            vec![Block::Document {
                tabs: vec!["Конфиденциальность".into(), "Соглашение".into()],
                tab: 1,
                sections: [
                    "Что это",
                    "Свободная программа",
                    "Правила использования",
                    "Карты, скины и музыка",
                    "Без гарантий",
                    "Не связано с osu!",
                    "Изменения",
                ]
                .map(String::from)
                .into(),
                section: 1,
                text: vec![(false, "Длинный абзац документа о программе. ".repeat(14))],
                open: (0, String::new()),
            }],
        ),
        base(
            2,
            vec![
                Block::Caption("Папка установки".into(), Badge::None),
                path(PathState::Usual),
                status(),
                Block::Settings(vec![(String::new(), (20..24).map(toggle).collect())]),
            ],
        ),
        base(
            3,
            vec![Block::Progress(Progress {
                title: "Копируем файлы".into(),
                done: 0.64,
                percent: "64%".into(),
                stages: vec![
                    (Stage::Done, "Папка готова".into()),
                    (Stage::Running, "Файлы игры".into()),
                    (Stage::Waiting, "Ярлыки".into()),
                    (Stage::Waiting, "Проверка".into()),
                ],
            })],
        ),
        base(
            4,
            vec![Block::Finale {
                title: "Всё готово".into(),
                lines: vec!["~/.local/share/slam/app".into(), "Ярлык в меню".into()],
            }],
        ),
        base(
            0,
            (0..1)
                .map(|_| Block::Options((30..34).map(|i| option(i, i == 30)).collect()))
                .collect(),
        ),
        base(
            1,
            vec![
                Block::Caption("Сейчас".into(), Badge::None),
                path(PathState::Shown),
                Block::Caption("Новая папка".into(), Badge::None),
                path(PathState::Usual),
                status(),
            ],
        ),
        base(
            1,
            vec![
                Block::Caption("Ваши данные".into(), Badge::None),
                Block::Options(vec![option(40, true), option(41, false)]),
                Block::Note("Папки osu! и lazer не трогаем. ".repeat(3)),
            ],
        ),
        base(
            0,
            vec![Block::Message {
                tone: Tone::Warning,
                title: "Ждём, пока игра закроется".into(),
                note: "Сами её не закрываем: вдруг вы на середине карты.".into(),
            }],
        ),
        base(
            2,
            vec![
                Block::Caption("Папка установки".into(), Badge::None),
                path(PathState::Error),
                Block::Message {
                    tone: Tone::Error,
                    title: "Сюда нельзя без прав администратора".into(),
                    note: "С ними пришлось бы подтверждать каждое обновление. ".repeat(2),
                },
                Block::Button(
                    3,
                    r"Вернуть C:\Users\player\AppData\Local\Programs\SLAM".into(),
                ),
            ],
        ),
    ];
    pages[5].skip = "Установить ещё одну копию".into();
    pages[7].action = Action::Hold;
    pages[7].next = "Удерживайте, чтобы удалить".into();
    pages[9].action = Action::Disabled;
    pages
}

#[test]
fn every_screen_fits_the_window() {
    for (i, page) in screens().iter().enumerate() {
        let content = laid(page, WIDTH, HEIGHT);
        assert!(
            content.text_bottom() <= FOOT - 8.0,
            "screen {i}: {}",
            content.text_bottom()
        );
        for part in &content.parts {
            if let compose::Piece::Plate { rect, .. } = part.piece {
                assert!(rect.x >= -0.5 && rect.y >= -0.5, "screen {i}: {part:?}");
                assert!(rect.x + rect.width <= WIDTH + 0.5, "screen {i}: {part:?}");
                assert!(rect.y + rect.height <= HEIGHT + 0.5, "screen {i}: {part:?}");
                if part.block.is_some() {
                    assert!(rect.y + rect.height <= FOOT, "screen {i}: {part:?}");
                }
            }
        }
    }
}

#[test]
fn the_window_is_the_programs_own_and_its_rail_is_not_pressed() {
    let content = laid(&screens()[0], 1840.0, 1400.0);
    let window = content.window();
    assert_eq!((window.x, window.y), (0.0, 0.0));
    assert_eq!((window.width, window.height), (1840.0, 1400.0));
    assert_eq!(content.unit, 2.0);
    for step in 0..4 {
        assert_eq!(content.place_of(Hit::Step(step)), None);
    }
}

#[test]
fn buttons_take_the_pointer_and_empty_ones_do_not() {
    let page = base(1, Vec::new());
    let content = laid(&page, WIDTH, HEIGHT);
    let mut welcome = Welcome::default();
    welcome.open(Arc::clone(&content), 0, &Theme::default());
    assert_eq!(click(&mut welcome, Hit::Next), Some(WelcomeEvent::Next));
    assert_eq!(click(&mut welcome, Hit::Back), Some(WelcomeEvent::Back));
    assert_eq!(click(&mut welcome, Hit::Close), Some(WelcomeEvent::Close));
    assert_eq!(content.place_of(Hit::Skip), None);

    let mut bare = page.clone();
    bare.next.clear();
    bare.back.clear();
    bare.closable = false;
    let content = laid(&bare, WIDTH, HEIGHT);
    for hit in [Hit::Next, Hit::Back, Hit::Skip, Hit::Close] {
        assert_eq!(content.place_of(hit), None, "{hit:?}");
    }

    let mut aside = page;
    aside.skip = "Установить ещё одну копию".into();
    welcome.show(laid(&aside, WIDTH, HEIGHT), SECOND);
    assert_eq!(click(&mut welcome, Hit::Skip), Some(WelcomeEvent::Aside));
}

#[test]
fn a_disabled_main_button_takes_no_pointer() {
    let content = laid(&screens()[9], WIDTH, HEIGHT);
    assert_eq!(content.place_of(Hit::Next), None);
    assert!(content.place_of(Hit::Control(3)).is_some());
}

#[test]
fn a_dangerous_button_asks_only_when_held_to_the_end() {
    let theme = Theme::default();
    let hold = Theme::ns(theme.hold_confirm_ms);
    let content = laid(&screens()[7], WIDTH, HEIGHT);
    let at = content.place_of(Hit::Next).unwrap();
    let mut welcome = Welcome::default();
    welcome.open(Arc::clone(&content), 0, &theme);
    // Let go early.
    assert_eq!(welcome.press(at, SECOND), None);
    assert_eq!(welcome.update(SECOND + hold / 2), None);
    assert!(welcome.frame(SECOND + hold / 2, &theme).hold > 0.4);
    assert_eq!(welcome.release(at, SECOND + hold / 2), None);
    assert_eq!(welcome.update(3 * SECOND + hold), None);
    // Held to the end: once.
    let from = 5 * SECOND;
    assert_eq!(welcome.press(at, from), None);
    assert_eq!(welcome.update(from + hold - 1_000_000), None);
    assert_eq!(welcome.update(from + hold), Some(WelcomeEvent::Next));
    assert_eq!(welcome.update(from + hold + SECOND), None);
    assert_eq!(welcome.release(at, from + 2 * hold), None);
    // The pointer leaving drops it.
    let from = 10 * SECOND;
    welcome.press(at, from);
    welcome.pointer([0.0, 0.0], from + hold / 2);
    assert_eq!(welcome.update(from + 2 * hold), None);
    // The confirming key holds it too.
    let from = 20 * SECOND;
    assert_eq!(welcome.hold_key(true, from), None);
    assert_eq!(welcome.update(from + hold), Some(WelcomeEvent::Next));
}

#[test]
fn a_dangerous_button_is_held_with_the_animations_off() {
    let theme = Theme {
        animations: Animations::Off,
        ..Theme::default()
    };
    let content = laid(&screens()[7], WIDTH, HEIGHT);
    let at = content.place_of(Hit::Next).unwrap();
    let mut welcome = Welcome::default();
    welcome.open(content, 0, &theme);
    welcome.press(at, SECOND);
    assert_eq!(welcome.update(SECOND + 1_000_000), None);
    let hold = Theme::ns(theme.hold_confirm_ms);
    assert_eq!(welcome.update(SECOND + hold), Some(WelcomeEvent::Next));
}

#[test]
fn work_going_on_keeps_its_card_and_another_rail_turns_the_page() {
    let theme = Theme::default();
    let mut welcome = Welcome::default();
    welcome.open(laid(&screens()[3], WIDTH, HEIGHT), 0, &theme);
    let mut on = screens()[3].clone();
    if let Block::Progress(work) = &mut on.blocks[0] {
        work.done = 0.9;
        work.percent = "90%".into();
    }
    welcome.show(laid(&on, WIDTH, HEIGHT), SECOND);
    assert_eq!(welcome.frame(SECOND, &theme).blocks, [1.0; MAX_BLOCKS]);
    assert_eq!(welcome.frame(SECOND, &theme).controls[0], 0.64);
    assert_eq!(welcome.frame(2 * SECOND, &theme).controls[0], 0.9);

    on.steps.truncate(2);
    welcome.show(laid(&on, WIDTH, HEIGHT), 2 * SECOND);
    assert_eq!(welcome.frame(2 * SECOND, &theme).turn, 0.0);
}

#[test]
fn a_window_of_another_shape_is_filled_to_its_edges() {
    let page = &screens()[2];
    for (width, height) in [(951.0, 1028.0), (1600.0, 700.0), (644.0, 406.0)] {
        let content = laid(page, width, height);
        let unit = (width / WIDTH).min(height / HEIGHT);
        let next = content.area_of(Hit::Next).unwrap();
        assert!((next.x + next.width - (width - 30.0 * unit)).abs() < 0.5);
        assert!((next.y + next.height - (height - 22.0 * unit)).abs() < 0.5);
        assert!(content.text_bottom() <= height);
    }
}
