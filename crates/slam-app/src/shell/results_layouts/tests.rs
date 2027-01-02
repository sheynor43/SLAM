use std::path::PathBuf;
use std::time::{Duration, Instant};

use slam_text::FontRegistry;
use slam_ui::hud_editor::{EditorEvent, EditorScreen, SaveTo};
use slam_ui::i18n::Localizer;
use slam_ui::theme::Theme;
use slam_ui::widgets::DropdownView;

use super::*;
use crate::hud_layouts::worker::LayoutDropdown;

/// A shell on the results layouts screen, its thread on a store of its own.
fn shell(tag: &str) -> (ShellState, PathBuf) {
    let root = std::env::temp_dir().join(format!("slam-results-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let registry = Arc::new(FontRegistry::with_builtin());
    let dropdown: LayoutDropdown = Box::new(move |own| {
        let options: Vec<String> = own.iter().map(|(_, n)| n.clone()).collect();
        DropdownView::new(Arc::clone(&registry), Theme::default(), &options)
    });
    let store = LayoutStore::results(root.join("results-layouts"));
    let (link, _views) = LayoutsLink::spawn(store.clone(), dropdown).expect("the thread starts");
    let mut s = ShellState::new(Theme::default(), 1920.0, 1080.0, 1.0)
        .with_settings(crate::settings::Settings::default())
        .with_results_layouts(link, store);
    s.set_localizer(Arc::new(Localizer::builtin().unwrap()));
    pump(&mut s, |s| s.results_layouts.entries.len() == 3);
    s.open_results_layouts(0);
    (s, root)
}

fn pump(s: &mut ShellState, done: impl Fn(&ShellState) -> bool) {
    let start = Instant::now();
    while !done(s) {
        assert!(start.elapsed() < Duration::from_secs(10), "no answer");
        s.tick_results_layouts(0);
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

#[test]
fn the_screen_lists_the_results_layouts_under_its_own_title() {
    let (mut s, root) = shell("list");
    let AppScreen::HudLayouts(screen) = s.stack.top() else {
        panic!("the layouts screen is not shown");
    };
    assert_eq!(screen.rows().len(), 3);
    assert!(screen.results());
    // SLAM, the default, is the active one; its picture is the parts of screen B.
    assert_eq!(screen.selected(), 2);
    // "Like lazer" is read from the skin, after the others.
    pump(&mut s, |s| {
        s.results_layouts
            .pictures()
            .is_some_and(|p| p.rows.iter().all(Option::is_some))
    });
    let pictures = s.results_layouts.pictures().unwrap();
    assert_eq!(pictures.selected.as_ref().map(|p| p.len()), Some(13));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_built_in_results_layout_is_edited_into_an_own_one_and_used() {
    let (mut s, root) = shell("edit");
    let _ = s.results_layouts_event(ScreenEvent::Edit(2));
    pump(&mut s, |s| matches!(s.stack.top(), AppScreen::HudEditor(_)));
    assert_eq!(s.editor.section, Section::Results);
    assert_eq!(editor(&s).document().elements().len(), 13);
    // The canvas knows every part's box from the results screen's own placing.
    s.tick_hud_editor(0);
    let doc = editor(&s).document();
    assert!((0..13).all(|i| doc.drawn(i).size != [0.0; 2]));
    assert_eq!(s.edited_board().map(|b| b.len()), Some(13));
    // Saved as a new layout, it is listed after the built-ins.
    let AppScreen::HudEditor(screen) = s.stack.top_mut() else {
        unreachable!()
    };
    let event = screen.sending(Some(EditorEvent::Save(SaveTo::NewLayout("Mine".into()))));
    s.editor_event(event.expect("no save is under way"), 0);
    pump(&mut s, |s| editor(s).title() == "Mine");
    s.editor_event(EditorEvent::Leave, 0);
    pump(&mut s, |s| s.results_layouts.entries.len() == 4);
    assert!(root.join("results-layouts/mine/layout.json").is_file());
    // Made active, the results screen takes its section.
    let _ = s.results_layouts_event(ScreenEvent::Activate(3));
    assert_eq!(s.settings.results.layout, "mine");
    pump(&mut s, |s| s.results_layouts.active.is_some());
    assert_eq!(s.results_layouts.active.as_ref().map(|a| a.len()), Some(13));
    // Deleted, the settings fall back to SLAM.
    let _ = s.results_layouts_event(ScreenEvent::Delete(3));
    pump(&mut s, |s| s.results_layouts.entries.len() == 3);
    assert_eq!(s.settings.results.layout, "builtin:slam");
    s.tick_results_layouts(0);
    assert!(s.results_layouts.active.is_none());
    let _ = std::fs::remove_dir_all(&root);
}

/// Asserts that `section` puts every part where the results screen's own SLAM has it in the
/// window of `s` at its interface scale.
fn assert_as_the_built_in(s: &ShellState, section: &[LayoutElement]) {
    use slam_ui::results::parts::BoardLayout;
    let [width, height] = s.size;
    let own = BoardLayout::from_section(section, width, height, &s.theme);
    let screen = BoardLayout::new(width, height, &s.theme);
    assert_eq!(own.parts().len(), screen.parts().len());
    for (a, b) in own.parts().iter().zip(screen.parts()) {
        for (p, q) in [([0.0; 2], [0.0; 2]), (a.size, b.size)] {
            let (p, q) = (a.map.apply(p), b.map.apply(q));
            let close = (0..2).all(|i| (p[i] - q[i]).abs() < 0.5);
            assert!(close, "{:?}: {p:?} {q:?}", a.part);
        }
    }
}

#[test]
fn a_copy_of_slam_keeps_its_look_at_another_interface_scale() {
    let (mut s, root) = shell("scale");
    s.size = [1920.0, 1080.0];
    s.settings.general.menu_scale = 0.8;
    s.theme.set_ui_scale(0.8);
    let _ = s.results_layouts_event(ScreenEvent::Edit(2));
    pump(&mut s, |s| matches!(s.stack.top(), AppScreen::HudEditor(_)));
    let opened = editor(&s).document().elements().to_vec();
    assert_as_the_built_in(&s, &opened);
    s.editor_event(EditorEvent::Leave, 0);
    pump(&mut s, |s| {
        matches!(s.stack.top(), AppScreen::HudLayouts(_))
    });
    // A new layout and a copy start from the same places.
    for (event, count) in [(ScreenEvent::New, 4), (ScreenEvent::Duplicate(2), 5)] {
        let _ = s.results_layouts_event(event);
        pump(&mut s, |s| s.results_layouts.entries.len() == count);
    }
    let own: Vec<LayoutId> = s.results_layouts.entries[3..]
        .iter()
        .map(|e| e.id.clone())
        .collect();
    for id in own {
        let file = root
            .join("results-layouts")
            .join(id.as_str())
            .join("layout.json");
        let layout = slam_ui::hud_layout::from_json(&std::fs::read_to_string(file).unwrap());
        assert_as_the_built_in(&s, &layout.unwrap().results);
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_skin_is_not_written_from_the_results_editor_yet() {
    let (mut s, root) = shell("skin");
    let _ = s.results_layouts_event(ScreenEvent::Edit(2));
    pump(&mut s, |s| matches!(s.stack.top(), AppScreen::HudEditor(_)));
    s.save_edited(SaveTo::Skin);
    assert!(!root.join("Skins").exists());
    let _ = std::fs::remove_dir_all(&root);
}

/// A 4x2 GIF of two frames.
fn gif_file(path: &std::path::Path) {
    let palette = [255, 0, 0, 0, 255, 0];
    let mut out = Vec::new();
    {
        let mut encoder = gif::Encoder::new(&mut out, 4, 2, &palette).unwrap();
        for i in 0..2u8 {
            let frame = gif::Frame {
                width: 4,
                height: 2,
                delay: 10,
                buffer: std::borrow::Cow::Owned(vec![i; 8]),
                ..gif::Frame::default()
            };
            encoder.write_frame(&frame).unwrap();
        }
    }
    std::fs::write(path, out).unwrap();
}

#[test]
fn a_gif_dropped_on_the_results_editor_comes_in_and_gets_its_box() {
    let (s, root) = shell("gif");
    let limits = slam_render::Limits {
        max_texture_size: 4096,
        max_uniform_block_size: 16384,
        max_uniform_buffer_slots: 12,
        max_texture_slots: 16,
    };
    let config = slam_render::upload::TextureLoaderConfig::new(limits);
    let (images, _uploads, _shown, _thread) = crate::results_images::spawn(&config).unwrap();
    let mut s = s.with_results_images(images);
    let _ = s.results_layouts_event(ScreenEvent::Edit(2));
    pump(&mut s, |s| matches!(s.stack.top(), AppScreen::HudEditor(_)));
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("cat.gif");
    gif_file(&file);
    assert!(s.editor_drop(&file));
    pump(&mut s, |s| editor(s).document().elements().len() == 14);
    let index = 13;
    let element = &editor(&s).document().elements()[index];
    assert!(slam_ui::results::images::is_image(element));
    // The image comes in, and the canvas gets its box: 4 by 2 mockup pixels at its scale.
    pump(&mut s, |s| s.results_layouts.editor_images.is_some());
    let images = s.edited_board_images().unwrap();
    assert_eq!(images[0].0, index);
    assert_eq!(images[0].1.delays.len(), 2);
    pump(&mut s, |s| {
        editor(s).document().drawn(index).size != [0.0; 2]
    });
    let [w, h] = editor(&s).document().drawn(index).size;
    assert!((w / h - 2.0).abs() < 1e-3, "{w} x {h}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_copy_of_like_stable_is_edited_with_stable_s_components_and_moves_retry() {
    let (mut s, root) = shell("stable");
    // Its row's picture is of stable's components.
    pump(&mut s, |s| {
        s.results_layouts
            .pictures()
            .is_some_and(|p| p.rows.iter().all(Option::is_some))
    });
    let pictures = s.results_layouts.pictures().unwrap();
    assert!(
        pictures.rows[0]
            .as_deref()
            .is_some_and(slam_ui::results::legacy::is_stable_section)
    );
    assert!(
        !pictures.rows[2]
            .as_deref()
            .is_some_and(slam_ui::results::legacy::is_stable_section)
    );
    let _ = s.results_layouts_event(ScreenEvent::Edit(0));
    pump(&mut s, |s| matches!(s.stack.top(), AppScreen::HudEditor(_)));
    let count = slam_ui::results::legacy::LEGACY_COUNT;
    assert_eq!(editor(&s).document().elements().len(), count);
    // The drawn components get their boxes; the ones stable's look does not draw stay
    // empty.
    s.tick_hud_editor(0);
    let doc = editor(&s).document();
    use slam_ui::results::legacy::Legacy;
    for l in [Legacy::Panel, Legacy::Grade, Legacy::Bar, Legacy::Heading] {
        assert_ne!(doc.drawn(l.default_index()).size, [0.0; 2], "{l:?}");
    }
    assert_eq!(doc.drawn(Legacy::Online.default_index()).size, [0.0; 2]);
    let AppScreen::HudEditor(screen) = s.stack.top_mut() else {
        unreachable!()
    };
    let event = screen.sending(Some(EditorEvent::Save(SaveTo::NewLayout("Mine".into()))));
    s.editor_event(event.expect("no save is under way"), 0);
    pump(&mut s, |s| editor(s).title() == "Mine");
    s.editor_event(EditorEvent::Leave, 0);
    pump(&mut s, |s| s.results_layouts.entries.len() == 4);
    // Made active, the results screen takes stable's look.
    let _ = s.results_layouts_event(ScreenEvent::Activate(3));
    pump(&mut s, |s| s.results_layouts.active.is_some());
    assert!(
        s.results_layouts
            .active
            .as_deref()
            .is_some_and(slam_ui::results::legacy::is_stable_section)
    );
    // With Retry 40 units lower, the results screen hits it there.
    s.ranking_art = Some(slam_ui::results::stable::StableArt {
        retry: Some(slam_ui::results::stable::ArtSize {
            size: [300.0, 90.0],
            density: 1.0,
        }),
        ..Default::default()
    });
    s.lay_out_results();
    let before = s.results_layout.buttons[0];
    let mut section = s.results_layouts.active.as_deref().unwrap().to_vec();
    section[Legacy::Retry.default_index()].position[1] += 40.0;
    s.results_layouts.active = Some(section.clone().into());
    s.lay_out_results();
    let after = s.results_layout.buttons[0];
    let unit = slam_ui::results::stable::Metrics::new(1920.0, 1080.0).ui(1.0);
    assert!(
        (after.y - before.y - 40.0 * unit).abs() < 0.5,
        "{before:?} {after:?}"
    );
    // Without Retry, nothing is hit there.
    section.remove(Legacy::Retry.default_index());
    s.results_layouts.active = Some(section.into());
    s.lay_out_results();
    assert_eq!(s.results_layout.buttons[0].width, 0.0);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn like_lazer_shows_the_skin_s_own_screen_only() {
    use slam_ui::hud_layout::{Anchor, ComponentKind, LayoutElement};
    let stable = results_builtin(ResultsChoice::Stable).results;
    let slam = results_builtin(ResultsChoice::Slam).results;
    // The built-in screens follow the skin themselves.
    assert!(!shows_own_screen(&stable));
    assert!(!shows_own_screen(&slam));
    // A skin's own places are its screen.
    let mut moved = stable.clone();
    moved[3].position[0] -= 10.0;
    assert!(shows_own_screen(&moved));
    let mut parts = slam.clone();
    parts.pop();
    assert!(shows_own_screen(&parts));
    // lazer's Argon panels are drawn too (ADR-0307), alone as well.
    assert!(shows_own_screen(
        &slam_ui::results::argon::builtin_argon_section()
    ));
    let argon = vec![LayoutElement::new(
        ComponentKind::Unknown("osu.Game.Screens.RankingV2.Argon.ArgonScoreRankDisplay".into()),
        Anchor::Centre,
        [0.0, 0.0],
    )];
    assert!(shows_own_screen(&argon));
    // A type SLAM does not draw is still not a screen.
    let unknown = vec![LayoutElement::new(
        ComponentKind::Unknown("osu.Game.Screens.RankingV2.Argon.SomethingNew".into()),
        Anchor::Centre,
        [0.0, 0.0],
    )];
    assert!(!shows_own_screen(&unknown));
}

#[test]
fn a_results_layout_is_exported_to_a_slamresults() {
    let (mut s, root) = shell("export");
    let _ = s.results_layouts_event(ScreenEvent::Export(0));
    let exports = root.join("exports");
    let start = Instant::now();
    let file = loop {
        s.tick_results_layouts(0);
        let found = std::fs::read_dir(&exports).ok().and_then(|mut d| d.next());
        if let Some(entry) = found {
            break entry.unwrap().path();
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "nothing exported"
        );
        std::thread::sleep(Duration::from_millis(2));
    };
    assert_eq!(
        file.extension().and_then(|e| e.to_str()),
        Some("slamresults")
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_settings_list_and_the_layouts_screen_pick_the_same_layout() {
    // With the settings panel open over the screen, its list's pick is the active row, and
    // a layout made active on the screen is its list's pick too (ADR-0313).
    let (mut s, root) = shell("parallel");
    let mut draft = s.settings.clone();
    draft.results.layout = ResultsChoice::Stable.id().to_owned();
    s.editing = Some(draft);
    assert_eq!(s.results_rows().1, Some(0));
    s.results_layouts_event(ScreenEvent::Activate(1));
    let skin = ResultsChoice::Skin.id();
    assert_eq!(s.settings.results.layout, skin);
    assert_eq!(s.editing.as_ref().unwrap().results.layout, skin);
    assert_eq!(s.results_rows().1, Some(1));
    let _ = std::fs::remove_dir_all(root);
}
