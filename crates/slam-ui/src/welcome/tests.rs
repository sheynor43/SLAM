use std::sync::Arc;

use slam_text::{FontRegistry, Icon};

use super::*;

const SECOND: u64 = 1_000_000_000;

fn choice(id: Id, title: &str, selected: bool, enabled: bool) -> Choice {
    Choice {
        id,
        mark: Mark::Text("A".into()),
        title: title.into(),
        note: "A note about it".into(),
        badge: Badge::Good("found".into()),
        selected,
        enabled,
    }
}

fn setting(id: Id, value: Value) -> Setting {
    Setting {
        id,
        label: "A setting".into(),
        note: "What it does".into(),
        value,
    }
}

fn page(step: usize) -> Page {
    let blocks = match step {
        0 => vec![
            Block::Caption("Language".into(), Badge::None),
            Block::Choices(vec![
                choice(1, "One", true, true),
                choice(2, "Two", false, true),
            ]),
            Block::Settings(vec![(
                String::new(),
                vec![setting(3, Value::Slider(0.4, "80%".into()))],
            )]),
            Block::Place(
                Icon::File,
                "/home/player/osu!/Songs".into(),
                "Found".into(),
                Badge::Good("found".into()),
                (4, "Choose another".into()),
            ),
        ],
        1 => vec![
            Block::Import(
                vec![
                    choice(5, "Stable", true, true),
                    choice(6, "Lazer", false, true),
                ],
                "What changes".into(),
                vec![Fact {
                    changes: true,
                    name: "Volume".into(),
                    value: "30 / 30%".into(),
                }],
            ),
            Block::Choices(vec![choice(7, "Beatmaps", false, false)]),
        ],
        2 => vec![Block::Settings(vec![
            (
                "Sound".into(),
                vec![
                    setting(8, Value::Slider(1.0, "100%".into())),
                    setting(9, Value::Toggle(true)),
                ],
            ),
            (
                "Skin".into(),
                vec![
                    setting(10, Value::Stepper("A skin".into())),
                    setting(
                        11,
                        Value::Keys(vec![(12, "Z".into()), (13, "X".into())], Some(13)),
                    ),
                ],
            ),
        ])],
        3 => vec![Block::Guide {
            tabs: ["Menu", "Song select", "Play"].map(String::from).into(),
            tab: 1,
            scene: Scene::SongSelect,
            place: 2,
            title: "Mods".into(),
            note: "They change the rules".into(),
            how: ["Open them", "Pick some", "Close them"]
                .map(String::from)
                .into(),
            key: Some(("F1".into(), "press".into(), false)),
        }],
        5 => vec![Block::Swatches(
            (0..13)
                .map(|i| Swatch {
                    id: 40 + i,
                    name: "A scheme".into(),
                    colours: [slam_render::Color::WHITE; 4],
                    selected: i == 0,
                })
                .collect(),
        )],
        _ => vec![Block::Features(
            [
                Scene::Pins,
                Scene::Builder,
                Scene::Hud,
                Scene::Practice,
                Scene::Presets,
                Scene::Sounds,
            ]
            .map(|scene| Feature {
                icon: Icon::Pin,
                title: "A feature".into(),
                note: "What it is good for, in a line or so".into(),
                place: "Settings".into(),
                scene,
            })
            .into(),
            0,
        )],
    };
    Page {
        step,
        steps: [
            "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine",
        ]
        .map(String::from)
        .into(),
        frame: Frame::Welcome,
        closable: true,
        action: Action::Primary,
        subtitle: "Quick setup".into(),
        again: "Open again: the settings".into(),
        title: "A title".into(),
        lead: "A lead".into(),
        blocks,
        skip: "Skip".into(),
        back: "Back".into(),
        next: "Next".into(),
    }
}

fn laid(page: &Page, width: f32, height: f32) -> Arc<WelcomeContent> {
    let fonts = Arc::new(FontRegistry::with_builtin());
    Arc::new(WelcomeContent::new(
        page,
        fonts,
        &Theme::default(),
        width,
        height,
    ))
}

fn opened(step: usize) -> (Welcome, Arc<WelcomeContent>) {
    let content = laid(&page(step), 1920.0, 1080.0);
    let mut welcome = Welcome::default();
    welcome.open(Arc::clone(&content), 0, &Theme::default());
    (welcome, content)
}

fn click(welcome: &mut Welcome, hit: Hit) -> Option<WelcomeEvent> {
    let at = welcome.content().unwrap().place_of(hit).unwrap();
    welcome.press(at, SECOND);
    welcome.release(at, SECOND)
}

#[test]
fn language_flags_and_single_line_names_fit_both_frames() {
    let languages = [
        (Flag::Gb, "English"),
        (Flag::Ru, "Русский"),
        (Flag::Cn, "简体中文"),
    ];
    for (frame, width, height) in [
        (Frame::Welcome, 1920.0, 1080.0),
        (Frame::Welcome, 640.0, 480.0),
        (Frame::Installer, 920.0, 580.0),
    ] {
        let mut page = page(0);
        page.frame = frame;
        let items = languages
            .iter()
            .enumerate()
            .map(|(i, &(flag, name))| Choice {
                id: i as Id,
                mark: Mark::Flag(flag),
                title: name.into(),
                enabled: true,
                ..Choice::default()
            })
            .collect();
        page.blocks = vec![match frame {
            Frame::Welcome => Block::Choices(items),
            Frame::Installer => Block::Options(items),
        }];
        let content = laid(&page, width, height);
        for (i, (flag, name)) in languages.into_iter().enumerate() {
            let card = content.area_of(Hit::Control(i as Id)).unwrap();
            let image = content
                .parts
                .iter()
                .find_map(|part| match part.piece {
                    compose::Piece::Flag { rect, flag: f } if f == flag => Some(rect),
                    _ => None,
                })
                .unwrap();
            let (x, layout) = content
                .parts
                .iter()
                .find_map(|part| match part.piece {
                    compose::Piece::Text { line, at, .. } if content.lines[line].text == name => {
                        Some((at[0], &content.lines[line].layout))
                    }
                    _ => None,
                })
                .unwrap();
            assert_eq!(layout.lines().len(), 1);
            assert!((image.width / image.height - 4.0 / 3.0).abs() < 0.001);
            assert!((image.centre()[1] - card.centre()[1]).abs() < 0.01);
            assert!(card.x < image.x && image.x + image.width < x);
            assert!(x + layout.width() < card.x + card.width);
        }
    }
}

#[test]
fn it_stays_inside_windows_of_any_shape() {
    for (width, height) in [
        (1920.0, 1080.0),
        (1024.0, 768.0),
        (640.0, 480.0),
        (2560.0, 600.0),
    ] {
        for step in 0..STEPS {
            let content = laid(&page(step), width, height);
            let window = content.window();
            assert!(window.x >= 0.0 && window.y >= 0.0, "{width}×{height}");
            assert!(window.x + window.width <= width && window.y + window.height <= height);
            for part in &content.parts {
                if let compose::Piece::Plate { rect, .. } = part.piece {
                    assert!(rect.x >= window.x - 0.5, "step {step}: {part:?}");
                    assert!(rect.x + rect.width <= window.x + window.width + 0.5);
                    assert!(rect.y + rect.height <= window.y + window.height + 0.5);
                }
            }
        }
    }
}

#[test]
fn every_way_out_closes_and_the_buttons_step() {
    let (mut welcome, _) = opened(1);
    assert_eq!(click(&mut welcome, Hit::Close), Some(WelcomeEvent::Close));
    assert_eq!(click(&mut welcome, Hit::Skip), Some(WelcomeEvent::Close));
    assert_eq!(click(&mut welcome, Hit::Back), Some(WelcomeEvent::Back));
    assert_eq!(click(&mut welcome, Hit::Next), Some(WelcomeEvent::Next));
    assert_eq!(
        click(&mut welcome, Hit::Step(4)),
        Some(WelcomeEvent::Step(4))
    );
    let (welcome, content) = opened(0);
    assert!(welcome.is_open());
    assert_eq!(content.place_of(Hit::Back), None);
}

#[test]
fn a_disabled_choice_takes_no_pointer() {
    let (mut welcome, content) = opened(1);
    assert_eq!(content.place_of(Hit::Control(7)), None);
    assert_eq!(
        click(&mut welcome, Hit::Control(6)),
        Some(WelcomeEvent::Control(6))
    );
}

#[test]
fn a_press_let_go_elsewhere_does_nothing() {
    let (mut welcome, content) = opened(0);
    welcome.press(content.place_of(Hit::Control(2)).unwrap(), 0);
    let elsewhere = content.place_of(Hit::Next).unwrap();
    assert_eq!(welcome.release(elsewhere, SECOND), None);
}

#[test]
fn a_slider_follows_the_pointer_past_its_ends() {
    let (mut welcome, content) = opened(0);
    let [x, y] = content.place_of(Hit::Slider(3)).unwrap();
    let slid = |event: Option<WelcomeEvent>| match event {
        Some(WelcomeEvent::Slide { id: 3, to, done }) => (to, done),
        other => panic!("{other:?}"),
    };
    let (to, done) = slid(welcome.press([x, y], 0));
    assert!((to - 0.5).abs() < 0.01 && !done);
    assert_eq!(slid(welcome.pointer([-50.0, 0.0], 1)), (0.0, false));
    assert_eq!(slid(welcome.release([5000.0, y], 1)), (1.0, true));
    assert_eq!(welcome.pointer([x, y], 2), None);
}

#[test]
fn the_guide_has_its_places_and_tabs() {
    let (mut welcome, content) = opened(3);
    for place in 0..Scene::SongSelect.places().len() {
        let hit = Hit::Place(place as u8);
        assert_eq!(content.hit(content.place_of(hit).unwrap()), Some(hit));
    }
    assert_eq!(click(&mut welcome, Hit::Tab(0)), Some(WelcomeEvent::Tab(0)));
    for scene in [
        Scene::Menu,
        Scene::SongSelect,
        Scene::Play,
        Scene::Settings,
        Scene::Skins,
    ] {
        let mut page = page(3);
        if let Block::Guide { scene: shown, .. } = &mut page.blocks[0] {
            *shown = scene;
        }
        let content = laid(&page, 1920.0, 1080.0);
        let last = scene.places().len() as u8;
        assert!(content.place_of(Hit::Place(last - 1)).is_some());
        assert_eq!(content.place_of(Hit::Place(last)), None, "{scene:?}");
    }
}

#[test]
fn a_step_slides_the_page_the_way_the_player_goes() {
    let theme = Theme::default();
    let (mut welcome, _) = opened(1);
    let forward = laid(&page(2), 1920.0, 1080.0);
    welcome.show(forward, SECOND);
    let frame = welcome.frame(SECOND, &theme);
    assert!(frame.forward && frame.turn == 0.0 && frame.rail == 1.0);
    assert!(welcome.leaving(SECOND, &theme).is_some());
    // The blocks come one after another.
    let half = welcome.frame(SECOND + ns(120.0), &theme);
    assert!(half.blocks[0] > half.blocks[1] && half.blocks[1] > half.blocks[3]);
    let settled = welcome.frame(2 * SECOND, &theme);
    assert_eq!((settled.turn, settled.rail), (1.0, 2.0));
    assert_eq!(settled.blocks, [1.0; MAX_BLOCKS]);
    assert!(welcome.leaving(2 * SECOND, &theme).is_none());
    welcome.show(laid(&page(0), 1920.0, 1080.0), 3 * SECOND);
    assert!(!welcome.frame(3 * SECOND, &theme).forward);
}

#[test]
fn a_changed_value_moves_and_changed_words_fade_in_alone() {
    let theme = Theme::default();
    let (mut welcome, _) = opened(0);
    let mut changed = page(0);
    if let Block::Choices(items) = &mut changed.blocks[1] {
        items[0].selected = false;
        items[1].selected = true;
    }
    welcome.show(laid(&changed, 1920.0, 1080.0), SECOND);
    let start = welcome.frame(SECOND, &theme);
    assert_eq!(start.blocks, [1.0; MAX_BLOCKS], "no text changed");
    assert_eq!(&start.controls[..2], &[1.0, 0.0]);
    let end = welcome.frame(2 * SECOND, &theme);
    assert_eq!(&end.controls[..2], &[0.0, 1.0]);

    changed.blocks[0] = Block::Caption("Язык".into(), Badge::None);
    welcome.show(laid(&changed, 1920.0, 1080.0), 2 * SECOND);
    let frame = welcome.frame(2 * SECOND, &theme);
    assert_eq!((frame.blocks[0], frame.blocks[1]), (1.0, 0.0));
    assert_eq!(frame.blocks[2], 1.0);
}

#[test]
fn less_motion_only_fades_and_none_is_at_once() {
    let mut theme = Theme {
        animations: Animations::Off,
        ..Theme::default()
    };
    let mut welcome = Welcome::default();
    welcome.open(laid(&page(0), 1920.0, 1080.0), SECOND, &theme);
    let frame = welcome.frame(SECOND, &theme);
    assert_eq!((frame.openness, frame.turn), (1.0, 1.0));
    assert_eq!(frame.blocks, [1.0; MAX_BLOCKS]);
    welcome.close(SECOND, &theme);
    assert!(!welcome.shows(SECOND, &theme));

    theme.animations = Animations::Reduced;
    welcome.open(laid(&page(0), 1920.0, 1080.0), SECOND, &theme);
    let frame = welcome.frame(SECOND + ns(60.0), &theme);
    assert!(frame.blocks[0] > 0.0 && frame.blocks[0] < 1.0);
    assert_eq!(frame.blocks[0], frame.blocks[5], "without the wave");
}

#[test]
fn closed_it_takes_nothing() {
    let theme = Theme::default();
    let (mut welcome, content) = opened(0);
    welcome.close(SECOND, &theme);
    let at = content.place_of(Hit::Next).unwrap();
    assert_eq!(welcome.press(at, SECOND), None);
    assert_eq!(welcome.release(at, SECOND), None);
    assert!(welcome.shows(SECOND, &theme), "it goes");
    assert!(!welcome.shows(2 * SECOND, &theme));
}

#[test]
fn every_colour_scheme_can_be_pressed_and_its_name_fits() {
    let (mut welcome, content) = opened(5);
    for i in 0..13 {
        let event = click(&mut welcome, Hit::Control(40 + i));
        assert_eq!(event, Some(WelcomeEvent::Control(40 + i)));
    }
    let first = content.place_of(Hit::Control(40)).unwrap();
    let eighth = content.place_of(Hit::Control(47)).unwrap();
    assert!(first[0] == eighth[0] && first[1] < eighth[1], "in rows");
}

#[test]
fn the_guide_comes_closer_to_each_place_and_sees_another_screen_whole_first() {
    let theme = Theme::default();
    let shown = |scene: Scene, place: usize| {
        let mut page = page(3);
        if let Block::Guide {
            scene: s, place: p, ..
        } = &mut page.blocks[0]
        {
            (*s, *p) = (scene, place);
        }
        laid(&page, 1920.0, 1080.0)
    };
    for scene in Scene::ALL {
        for place in 0..scene.places().len() {
            let (_, [x, y, size, left, top, w, h]) = shown(scene, place).camera().unwrap();
            assert!(x >= 0.0 && y >= 0.0 && x + size <= 1.001 && y + size <= 1.001);
            let inside = left >= x - 0.001
                && top >= y - 0.001
                && left + w <= x + size + 0.001
                && top + h <= y + size + 0.001;
            assert!(inside, "{scene:?} {place}");
        }
    }
    let mut welcome = Welcome::default();
    welcome.open(shown(Scene::Menu, 0), 0, &theme);
    assert_eq!(welcome.frame(0, &theme).camera, WHOLE);
    let first = welcome.frame(SECOND, &theme);
    assert!(first.camera[2] < 1.0);
    // Another place of the screen: from where it is, its words anew, the picture still.
    let mut next = page(3);
    if let Block::Guide {
        scene,
        place,
        title,
        ..
    } = &mut next.blocks[0]
    {
        (*scene, *place, *title) = (Scene::Menu, 2, "Music".into());
    }
    welcome.show(laid(&next, 1920.0, 1080.0), SECOND);
    let frame = welcome.frame(SECOND, &theme);
    assert_eq!(frame.camera, first.camera);
    assert_eq!((frame.blocks[1], frame.blocks[2]), (1.0, 0.0));
    welcome.show(shown(Scene::Play, 0), 2 * SECOND);
    assert_eq!(welcome.frame(2 * SECOND, &theme).camera, WHOLE);
}

#[test]
fn a_steppers_next_option_slides_in_the_way_of_the_arrow() {
    let theme = Theme::default();
    let with = |option: &str| {
        let mut page = page(2);
        if let Block::Settings(cards) = &mut page.blocks[0] {
            cards[1].1[0].value = Value::Stepper(option.into());
        }
        laid(&page, 1920.0, 1080.0)
    };
    let mut welcome = Welcome::default();
    welcome.open(with("One"), 0, &theme);
    assert_eq!(welcome.frame(SECOND, &theme).swap, None);
    assert_eq!(
        click(&mut welcome, Hit::Arrow(10, -1)),
        Some(WelcomeEvent::Arrow(10, -1))
    );
    welcome.show(with("Two"), SECOND);
    let (id, t, way) = welcome.frame(SECOND, &theme).swap.unwrap();
    assert_eq!((id, t, way), (Swapped::Option(10), 0.0, -1.0));
    // The page laid out again for another reason does not begin it anew.
    welcome.show(with("Two"), SECOND + ns(100.0));
    let (_, t, _) = welcome.frame(SECOND + ns(100.0), &theme).swap.unwrap();
    assert!(t > 0.4);
    assert!(welcome.swapped(SECOND + ns(100.0), &theme).is_some());
    assert_eq!(welcome.frame(2 * SECOND, &theme).swap, None);
    assert!(welcome.swapped(2 * SECOND, &theme).is_none());
}

#[test]
fn a_document_shows_its_sections_and_the_text_of_one() {
    let mut page = page(3);
    page.blocks = vec![Block::Document {
        tabs: vec!["Privacy".into(), "Agreement".into()],
        tab: 0,
        sections: ["One", "Two", "Three"].map(String::from).into(),
        section: 1,
        text: vec![(false, "A paragraph.".into()), (true, "An item.".into())],
        open: (77, "Open".into()),
    }];
    let content = laid(&page, 1920.0, 1080.0);
    for hit in [Hit::Tab(1), Hit::Place(2), Hit::Control(77)] {
        assert_eq!(content.hit(content.place_of(hit).unwrap()), Some(hit));
    }
    assert!(content.text_bottom() < content.window().y + content.window().height);
}

#[test]
fn only_the_words_change_from_section_to_section() {
    let theme = Theme::default();
    let at = |tab: usize, section: usize| {
        let mut page = page(3);
        page.blocks = vec![Block::Document {
            tabs: vec!["Privacy".into(), "Agreement".into()],
            tab,
            sections: ["One", "Two", "Three"].map(|s| format!("{s} {tab}")).into(),
            section,
            text: vec![(false, format!("Words of {tab} {section}"))],
            open: (77, "Open".into()),
        }];
        laid(&page, 1920.0, 1080.0)
    };
    let mut welcome = Welcome::default();
    welcome.open(at(0, 0), 0, &theme);
    welcome.show(at(0, 2), SECOND);
    let start = welcome.frame(SECOND, &theme);
    assert_eq!(start.blocks, [1.0; MAX_BLOCKS], "nothing comes in anew");
    assert_eq!(start.swap, Some((Swapped::Words, 0.0, 1.0)));
    // The frame of the one chosen is on its way there.
    let (half, end) = (SECOND + ns(60.0), 2 * SECOND);
    let picked = |frame: WelcomeFrame| frame.controls[1];
    assert_eq!(picked(start), 0.0);
    assert!(picked(welcome.frame(half, &theme)) > 0.0);
    assert_eq!(picked(welcome.frame(end, &theme)), 2.0);
    assert_eq!(welcome.frame(end, &theme).swap, None);
    // Up the list it goes the other way; another document brings its own list.
    welcome.show(at(0, 1), end);
    let up = welcome.frame(end, &theme).swap.unwrap();
    assert_eq!(up.2, -1.0);
    welcome.show(at(1, 0), 3 * SECOND);
    let other = welcome.frame(3 * SECOND, &theme);
    assert_eq!((other.blocks[1], other.blocks[2]), (1.0, 0.0));
    assert_eq!(other.swap, Some((Swapped::Words, 0.0, 1.0)));
}

mod installer;
