use std::time::{Duration, Instant};

use slam_text::FontRegistry;
use slam_ui::i18n::Localizer;
use slam_ui::theme::Theme;
use slam_ui::widgets::DropdownView;

use super::*;
use crate::hud_layouts::LayoutStore;
use crate::hud_layouts::worker::{LayoutDropdown, LayoutsLink};

/// A shell on the layouts screen, with a skin `Cool` chosen that has a lazer layout.
fn shell(tag: &str) -> (ShellState, PathBuf) {
    let root = std::env::temp_dir().join(format!("slam-editor-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let skin = root.join("Skins/Cool");
    std::fs::create_dir_all(&skin).unwrap();
    std::fs::write(
        skin.join("MainHUDComponents.json"),
        include_str!(
            "../../../../slam-formats/tests/data/lazer_hud/modified-classic-20260806.json"
        ),
    )
    .unwrap();
    let registry = Arc::new(FontRegistry::with_builtin());
    let dropdown: LayoutDropdown = Box::new(move |own| {
        let options: Vec<String> = own.iter().map(|(_, n)| n.clone()).collect();
        DropdownView::new(Arc::clone(&registry), Theme::default(), &options)
    });
    let store = LayoutStore::new(root.join("hud-layouts"));
    let (link, _views) = LayoutsLink::spawn(store.clone(), dropdown).expect("the thread starts");
    let mut settings = crate::settings::Settings::default();
    settings.paths.songs = Some(root.join("Songs"));
    settings.skin.name = Some("Cool".into());
    let mut s = ShellState::new(Theme::default(), 1920.0, 1080.0, 1.0)
        .with_settings(settings)
        .with_layout_store(store)
        .with_layouts_link(link);
    s.set_localizer(Arc::new(Localizer::builtin().unwrap()));
    pump(&mut s, |s| s.layouts.entries.len() == 2);
    s.open_hud_layouts(0);
    (s, root)
}

fn pump(s: &mut ShellState, done: impl Fn(&ShellState) -> bool) {
    let start = Instant::now();
    while !done(s) {
        assert!(start.elapsed() < Duration::from_secs(10), "no answer");
        s.tick_hud_layouts(0);
        s.tick_hud_editor(0);
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn editor(s: &ShellState) -> &EditorScreen {
    match s.stack.top() {
        AppScreen::HudEditor(screen) => screen,
        _ => panic!("the editor is not shown"),
    }
}

fn open(s: &mut ShellState, id: &str) {
    s.edit_layout(LayoutId::parse(id).unwrap());
    pump(s, |s| matches!(s.stack.top(), AppScreen::HudEditor(_)));
}

/// Moves every element a step to the right.
fn nudge(s: &mut ShellState) {
    s.give_editor(EditorInput::Key(EditorKey::SelectAll), 0);
    s.give_editor(EditorInput::Key(EditorKey::Right), 0);
    assert!(editor(s).is_changed());
}

/// Saves as the dialog's button does.
fn save(s: &mut ShellState, to: SaveTo) {
    let AppScreen::HudEditor(screen) = s.stack.top_mut() else {
        panic!("the editor is not shown");
    };
    let event = screen.sending(Some(EditorEvent::Save(to)));
    s.editor_event(event.expect("no save is under way"), 0);
}

#[test]
fn a_built_in_layout_is_saved_as_a_new_one_and_edited_on() {
    let (mut s, root) = shell("new");
    open(&mut s, "builtin:skin");
    nudge(&mut s);
    let x = editor(&s).document().elements()[0].position[0];
    save(&mut s, SaveTo::NewLayout("Mine".into()));
    // The sprites the new layout took along are named by its elements.
    pump(&mut s, |s| {
        editor(s).title() == "Mine" && editor(s).document().elements()[0].sprite.is_some()
    });
    assert_eq!(editor(&s).document().elements()[0].position[0], x);
    assert!(!editor(&s).is_changed());
    assert_eq!(s.editor.id.as_ref().unwrap().as_str(), "mine");
    // From now on it is saved over.
    nudge(&mut s);
    save(&mut s, SaveTo::Layout);
    pump(&mut s, |s| !editor(s).is_changed());
    let store = LayoutStore::new(root.join("hud-layouts"));
    let saved = store.load(&LayoutId::parse("mine").unwrap()).unwrap();
    assert_eq!(saved.gameplay, editor(&s).document().elements());
    // Back, the layouts screen lists it.
    s.editor_event(EditorEvent::Leave, 0);
    pump(&mut s, |s| s.layouts.entries.len() == 3);
    assert!(matches!(s.stack.top(), AppScreen::HudLayouts(_)));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_skins_layout_is_saved_in_the_skin_and_in_a_new_one() {
    let (mut s, root) = shell("skin");
    let skins = root.join("Skins");
    let file = |skin: &str| skins.join(skin).join("MainHUDComponents.json");
    let before = std::fs::read_to_string(file("Cool")).unwrap();
    open(&mut s, "builtin:skin");
    nudge(&mut s);
    save(&mut s, SaveTo::NewSkin("Cool 2".into()));
    pump(&mut s, |s| !editor(s).is_changed());
    // The old skin stays as it was; the editor goes on with the new one.
    assert_eq!(std::fs::read_to_string(file("Cool")).unwrap(), before);
    assert!(file("Cool 2").is_file());
    assert_eq!(s.shown_skin_title(), "Cool 2");
    nudge(&mut s);
    save(&mut s, SaveTo::Skin);
    pump(&mut s, |s| !editor(s).is_changed());
    assert_eq!(std::fs::read_to_string(file("Cool")).unwrap(), before);
    let read = crate::hud_layouts::lazer::of_skin(&skins.join("Cool 2")).unwrap();
    let score = |elements: &[LayoutElement]| {
        let kind = slam_ui::hud_layout::ComponentKind::Score;
        elements
            .iter()
            .find(|e| e.component == kind)
            .unwrap()
            .position[0]
    };
    let shown = score(editor(&s).document().elements());
    assert!((score(&read.gameplay) - shown).abs() < 1e-3);
    // A name that is taken is refused; the changes stay.
    nudge(&mut s);
    save(&mut s, SaveTo::NewSkin("Cool".into()));
    std::thread::sleep(Duration::from_millis(100));
    s.tick_hud_layouts(0);
    assert!(editor(&s).is_changed());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn keys_and_text_reach_the_editor_and_nothing_under_it() {
    let (mut s, root) = shell("keys");
    open(&mut s, "builtin:stable");
    let press = |s: &mut ShellState, scancode| {
        let kind = InputKind::Key {
            scancode,
            down: true,
        };
        assert!(s.editor_input(kind, 0));
    };
    s.modifiers = 1;
    press(&mut s, KEY_A);
    let count = editor(&s).document().elements().len();
    assert_eq!(editor(&s).document().selected().len(), count);
    s.modifiers = 0;
    press(&mut s, crate::shell::KEY_DELETE);
    assert!(editor(&s).document().elements().is_empty());
    s.modifiers = 1;
    press(&mut s, KEY_Z);
    assert_eq!(editor(&s).document().elements().len(), count);
    // Pausing holds the picture, playing lets it go.
    s.modifiers = 0;
    press(&mut s, crate::shell::KEY_SPACE);
    assert!(s.editor.held_ms.is_some());
    press(&mut s, crate::shell::KEY_SPACE);
    assert!(s.editor.held_ms.is_none());
    assert!(!s.toolbar_available(0) && !s.settings_allowed());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn attached_elements_are_saved_to_a_skin_where_they_are() {
    let start = EditorStart {
        title: String::new(),
        source: Source::Stable,
        kind: Default::default(),
        elements: Builtin::Stable.layout().gameplay,
        game_scale: 1.0,
    };
    let mut screen = EditorScreen::new(start, 0);
    let attached = screen
        .document()
        .elements()
        .iter()
        .position(|e| e.attach.is_some())
        .expect("the song progress");
    screen.set_drawn(
        attached,
        Drawn {
            size: [40.0, 40.0],
            origin: [1000.0, 90.0],
        },
    );
    let element = &detached(&screen)[attached];
    assert!(element.attach.is_none());
    let canvas = screen.document().canvas();
    let unit = unit_scale(canvas.width, canvas.height);
    let x = element.anchor.fraction()[0] * canvas.width + element.position[0] * unit;
    assert!((x - 1000.0).abs() < 0.01);
}

#[test]
fn a_layout_is_saved_to_its_skin_whatever_it_is_shown_with() {
    let (mut s, root) = shell("shown");
    let file = |skin: &str| root.join("Skins").join(skin).join("MainHUDComponents.json");
    std::fs::create_dir_all(root.join("Skins/Other")).unwrap();
    std::fs::copy(file("Cool"), file("Other")).unwrap();
    let before = std::fs::read_to_string(file("Cool")).unwrap();
    open(&mut s, "builtin:skin");
    nudge(&mut s);
    s.layouts.shown_skin = Some(Some("Other".into()));
    save(&mut s, SaveTo::Skin);
    pump(&mut s, |s| !editor(s).is_changed());
    assert_ne!(std::fs::read_to_string(file("Cool")).unwrap(), before);
    assert_eq!(std::fs::read_to_string(file("Other")).unwrap(), before);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn save_and_leave_to_a_new_layout_leaves() {
    let (mut s, root) = shell("leave");
    open(&mut s, "builtin:stable");
    nudge(&mut s);
    // Deselects, asks, saves, and names the new layout as offered.
    for key in [
        EditorKey::Back,
        EditorKey::Back,
        EditorKey::Enter,
        EditorKey::Enter,
    ] {
        s.give_editor(EditorInput::Key(key), 0);
    }
    pump(&mut s, |s| {
        matches!(s.stack.top(), AppScreen::HudLayouts(_)) && s.layouts.entries.len() == 3
    });
    // Nothing opens the editor again.
    std::thread::sleep(Duration::from_millis(50));
    s.tick_hud_layouts(0);
    assert!(matches!(s.stack.top(), AppScreen::HudLayouts(_)));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn only_the_layout_of_the_skin_asked_for_last_opens() {
    let (mut s, root) = shell("asked");
    let other = root.join("Skins/Other");
    std::fs::create_dir_all(&other).unwrap();
    let id = LayoutId::parse("builtin:skin").unwrap();
    s.edit_layout(id.clone());
    s.layouts.shown_skin = Some(Some("Other".into()));
    s.edit_layout(id.clone());
    let cool = SkinRef {
        dir: Some(root.join("Skins/Cool")),
        profile: None,
    };
    s.open_editor(
        id,
        cool,
        Builtin::Stable.layout(),
        crate::hud_layouts::Section::Hud,
        0,
    );
    assert!(matches!(s.stack.top(), AppScreen::HudLayouts(_)));
    // The skin is switched again before the answer: the name is still the opened one's.
    s.layouts.shown_skin = Some(Some("Cool".into()));
    pump(&mut s, |s| matches!(s.stack.top(), AppScreen::HudEditor(_)));
    let name = "Other".to_owned();
    assert_eq!(*editor(&s).source(), Source::Skin { name });
    assert_eq!(s.editor.skin.dir, Some(other.clone()));
    // Stable's places hang on one another: not drawn, they are not written.
    assert!(!editor(&s).document().places_known());
    save(&mut s, SaveTo::Skin);
    std::thread::sleep(Duration::from_millis(50));
    s.tick_hud_layouts(0);
    assert!(!other.join("MainHUDComponents.json").exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn another_stretch_keeps_the_layouts_own_sprites() {
    let (mut s, root) = shell("seek");
    open(&mut s, "builtin:stable");
    nudge(&mut s);
    save(&mut s, SaveTo::NewLayout("Mine".into()));
    pump(&mut s, |s| editor(s).title() == "Mine");
    s.layouts.preview = crate::hud_preview::PreviewLink::recorded([1000.0, 9000.0]);
    s.layouts.preview_map = Some((root.join("map.osu"), 1000.0));
    let sprites = |s: &ShellState| match &s.layouts.preview.asked().unwrap().layouts[0] {
        Shown::Edited(_, sprites) => sprites.clone(),
        _ => panic!("another layout"),
    };
    s.tick_hud_editor(0);
    let own = sprites(&s);
    assert!(own.as_ref().is_some_and(|dir| dir.is_dir()));
    s.editor_event(EditorEvent::Seek(50_000.0), 0);
    s.tick_hud_editor(1);
    s.tick_hud_editor(1 + SEEK_NS);
    assert_eq!(s.layouts.preview.asked().unwrap().start_ms, 50_000.0);
    assert_eq!(sprites(&s), own);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_picture_goes_with_the_music_and_holds_it() {
    let (mut s, root) = shell("music");
    open(&mut s, "builtin:stable");
    s.layouts.preview = crate::hud_preview::PreviewLink::recorded([1000.0, 9000.0]);
    s.layouts.preview_map = Some((root.join("map.osu"), 1000.0));
    let ms = |s: &ShellState, now| s.preview_music(now);
    let tick = |s: &mut ShellState, at: f64, now: u64| {
        s.menu_track = Some((0, 0));
        s.menu_track_ms = Some(at);
        s.tick_hud_layouts(now);
    };
    tick(&mut s, 2000.0, 1);
    assert_eq!(ms(&s, 1), Some(2000.0));
    // Paused by the player, the music is not followed.
    tick(&mut s, 2000.0, 300_000_000);
    assert_eq!(ms(&s, 300_000_000), None);
    tick(&mut s, 2100.0, 300_000_001);
    assert_eq!(ms(&s, 300_000_001), Some(2100.0));
    // Held, the music stops too; let go, it plays on from there.
    s.editor_event(EditorEvent::PlayPause, 300_000_002);
    assert_eq!(s.take_music_commands().hold, Some(true));
    s.editor_event(EditorEvent::Seek(5000.0), 300_000_003);
    assert_eq!(s.take_music_commands().hold, None);
    s.editor_event(EditorEvent::PlayPause, 300_000_004);
    let commands = s.take_music_commands();
    assert_eq!(
        (commands.hold, commands.seek_ms),
        (Some(false), Some(5000.0))
    );
    // Until it is there the picture goes by itself.
    tick(&mut s, 2101.0, 300_000_005);
    assert_eq!(ms(&s, 300_000_005), None);
    tick(&mut s, 5500.0, 800_000_000);
    assert_eq!(ms(&s, 800_000_000), Some(5500.0));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn copied_elements_go_to_another_skin_and_layout() {
    let (mut s, root) = shell("clipboard");
    open(&mut s, "builtin:stable");
    save(&mut s, SaveTo::NewLayout("Mine".into()));
    pump(&mut s, |s| editor(s).title() == "Mine");
    let count = editor(&s).document().elements().len();
    let folder = editor(&s).document().elements()[0].sprite.clone();
    let folder = folder.expect("a new layout has its own sprites");
    let own = LayoutStore::new(root.join("hud-layouts"));
    let mine = own.sprites_dir(&LayoutId::parse("mine").unwrap()).unwrap();
    std::fs::write(mine.join(&folder).join("own.txt"), "mine").unwrap();
    for key in [EditorKey::SelectAll, EditorKey::Copy] {
        s.give_editor(EditorInput::Key(key), 0);
    }
    s.editor_event(EditorEvent::Leave, 0);
    // The skin's layout has no place for sprites.
    open(&mut s, "builtin:skin");
    let before = editor(&s).document().elements().len();
    s.give_editor(EditorInput::Key(EditorKey::Paste), 0);
    let pasted = &editor(&s).document().elements()[before..];
    assert_eq!(pasted.len(), count);
    assert!(pasted.iter().all(|e| e.sprite.is_none()));
    s.editor_event(EditorEvent::Leave, 0);
    // Another own layout gets copies of them.
    open(&mut s, "builtin:stable");
    save(&mut s, SaveTo::NewLayout("Other".into()));
    pump(&mut s, |s| editor(s).title() == "Other");
    s.give_editor(EditorInput::Key(EditorKey::Paste), 0);
    pump(&mut s, |s| {
        editor(s).document().elements()[count].sprite.is_some()
    });
    let new = editor(&s).document().elements()[count]
        .sprite
        .clone()
        .unwrap();
    pump(&mut s, |s| {
        let pasted = &editor(s).document().elements()[count..];
        pasted[0].sprite.is_some()
            && pasted
                .iter()
                .zip(&editor(s).document().elements()[..count])
                .all(|(p, own)| p.sprite.is_some() == own.sprite.is_some())
    });
    // The paste is one step, sprites and all.
    s.give_editor(EditorInput::Key(EditorKey::Undo), 0);
    assert_eq!(editor(&s).document().elements().len(), count);
    s.give_editor(EditorInput::Key(EditorKey::Redo), 0);
    assert_eq!(
        editor(&s).document().elements()[count].sprite.as_ref(),
        Some(&new)
    );
    let other = own.sprites_dir(&LayoutId::parse("other").unwrap()).unwrap();
    let copied = std::fs::read_to_string(other.join(new).join("own.txt"));
    assert_eq!(copied.unwrap(), "mine");
    let _ = std::fs::remove_dir_all(&root);
}

/// Writes an image `side` pixels wide; its bytes.
fn picture(path: &std::path::Path, side: u32) -> Vec<u8> {
    crate::screenshot::Frame {
        width: side,
        height: side,
        pixels: vec![200; (side * side * 4) as usize],
    }
    .write_png(path)
    .unwrap();
    std::fs::read(path).unwrap()
}

#[test]
fn a_dropped_image_waits_for_the_save_to_go_into_the_skin() {
    let (mut s, root) = shell("image");
    let skin = root.join("Skins/Cool");
    let theirs = picture(&skin.join("cat.png"), 2);
    let file = root.join("cat.png");
    let dropped = picture(&file, 5);
    open(&mut s, "builtin:skin");
    let count = editor(&s).document().elements().len();
    // Other files are the importer's.
    assert!(!s.editor_drop(&root.join("map.osz")));
    assert!(s.editor_drop(&file));
    pump(&mut s, |s| {
        editor(s).document().elements().len() == count + 1
    });
    let new = editor(&s).document().elements()[count].clone();
    assert!(slam_play::hud::is_sprite(&new.component) && new.sprite.is_some());
    assert_eq!(new.origin, slam_ui::hud_layout::Anchor::Centre);
    // Nothing is in the skin before the save.
    assert_eq!(std::fs::read_dir(&skin).unwrap().count(), 2);
    save(&mut s, SaveTo::Skin);
    pump(&mut s, |s| !editor(s).is_changed());
    assert_eq!(std::fs::read(skin.join("cat.png")).unwrap(), theirs);
    assert_eq!(
        std::fs::read(skin.join("slam-hud/cat.png")).unwrap(),
        dropped
    );
    let saved = editor(&s).document().elements()[count].clone();
    assert_eq!(saved.sprite, None);
    assert_eq!(saved.properties["sprite_name"], "slam-hud/cat.png");
    let read = crate::hud_layouts::lazer::of_skin(&skin).unwrap();
    let names = |elements: &[LayoutElement]| -> Vec<serde_json::Value> {
        let named = elements
            .iter()
            .filter_map(|e| e.properties.get("sprite_name"));
        named.cloned().collect()
    };
    assert_eq!(names(&read.gameplay), ["slam-hud/cat.png"]);
    // Copied to another skin, the image comes along.
    std::fs::create_dir_all(root.join("Skins/Other")).unwrap();
    s.give_editor(EditorInput::Key(EditorKey::Copy), 0);
    s.editor_event(EditorEvent::Leave, 0);
    s.layouts.shown_skin = Some(Some("Other".into()));
    open(&mut s, "builtin:skin");
    let count = editor(&s).document().elements().len();
    s.give_editor(EditorInput::Key(EditorKey::Paste), 0);
    pump(&mut s, |s| {
        let elements = editor(s).document().elements();
        elements.len() == count + 1 && elements[count].sprite.is_some()
    });
    save(&mut s, SaveTo::NewLayout("Mine".into()));
    pump(&mut s, |s| editor(s).title() == "Mine");
    let element = editor(&s).document().elements()[count].clone();
    let own = s.edited_sprites().unwrap().join(element.sprite.unwrap());
    assert_eq!(
        std::fs::read(own.join("slam-hud/cat.png")).unwrap(),
        dropped
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_image_is_chosen_from_the_skin_or_from_a_file() {
    let (mut s, root) = shell("choose");
    let skin = root.join("Skins/Cool");
    picture(&skin.join("dog.png"), 3);
    let (send, picked) = std::sync::mpsc::channel();
    let file = root.join("bird.png");
    let bird = picture(&file, 4);
    s = s.with_image_picker(
        Box::new(move || {
            let _ = send.send(file.clone());
        }),
        picked,
    );
    s.open_hud_layouts(0);
    open(&mut s, "builtin:stable");
    save(&mut s, SaveTo::NewLayout("Mine".into()));
    pump(&mut s, |s| editor(s).title() == "Mine");
    let count = editor(&s).document().elements().len();
    assert!(s.editor_drop(&skin.join("dog.png")));
    pump(&mut s, |s| {
        editor(s).document().elements().len() == count + 1
    });
    s.editor_event(EditorEvent::PickImage, 0);
    pump(&mut s, |s| {
        editor(s).document().elements()[count].properties["sprite_name"] == "bird.png"
    });
    let folder = editor(&s).document().elements()[count]
        .sprite
        .clone()
        .unwrap();
    let own = s.edited_sprites().unwrap().join(folder);
    assert_eq!(std::fs::read(own.join("bird.png")).unwrap(), bird);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_image_deleted_before_a_save_comes_back_with_undo() {
    let (mut s, root) = shell("undone");
    let file = root.join("cat.png");
    let bytes = picture(&file, 5);
    let folder_of = |s: &ShellState| {
        let elements = editor(s).document().elements();
        elements.last().unwrap().sprite.clone()
    };
    let shown = |s: &ShellState| {
        let folder = s.edited_sprites().unwrap().join(folder_of(s).unwrap());
        std::fs::read(folder.join("cat.png")).unwrap()
    };
    open(&mut s, "builtin:skin");
    let count = editor(&s).document().elements().len();
    assert!(s.editor_drop(&file));
    pump(&mut s, |s| {
        editor(s).document().elements().len() == count + 1
    });
    s.give_editor(EditorInput::Key(EditorKey::Delete), 0);
    save(&mut s, SaveTo::NewLayout("Mine".into()));
    pump(&mut s, |s| editor(s).title() == "Mine");
    s.give_editor(EditorInput::Key(EditorKey::Undo), 0);
    assert_eq!(editor(&s).document().elements().len(), count + 1);
    assert_eq!(shown(&s), bytes);
    // From the own layout on to a skin: the same.
    s.give_editor(EditorInput::Key(EditorKey::SelectAll), 0);
    s.give_editor(EditorInput::Key(EditorKey::Delete), 0);
    save(&mut s, SaveTo::NewSkin("Cool 3".into()));
    pump(&mut s, |s| !editor(s).is_changed());
    s.give_editor(EditorInput::Key(EditorKey::Undo), 0);
    assert_eq!(shown(&s), bytes);
    save(&mut s, SaveTo::Skin);
    pump(&mut s, |s| !editor(s).is_changed());
    let there = root.join("Skins/Cool 3/slam-hud/cat.png");
    assert_eq!(std::fs::read(there).unwrap(), bytes);
    let _ = std::fs::remove_dir_all(&root);
}
