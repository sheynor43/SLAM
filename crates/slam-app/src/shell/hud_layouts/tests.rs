use std::time::{Duration, Instant};

use slam_text::FontRegistry;
use slam_ui::hud_screen::Message;
use slam_ui::screen::Nav;
use slam_ui::theme::Theme;
use slam_ui::widgets::DropdownView;

use super::*;
use crate::hud_layouts::LayoutStore;
use crate::hud_layouts::worker::{LayoutDropdown, LayoutsLink};
use crate::shell::{AppScreen, ShellState};

fn shell(tag: &str, active: &str) -> (ShellState, std::path::PathBuf) {
    let root =
        std::env::temp_dir().join(format!("slam-shell-layouts-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let registry = Arc::new(FontRegistry::with_builtin());
    let dropdown: LayoutDropdown = Box::new(move |own| {
        let options: Vec<String> = own.iter().map(|(_, n)| n.clone()).collect();
        DropdownView::new(Arc::clone(&registry), Theme::default(), &options)
    });
    let (link, _views) = LayoutsLink::spawn(LayoutStore::new(root.join("hud-layouts")), dropdown)
        .expect("the thread starts");
    let mut settings = crate::settings::Settings::default();
    settings.hud.layout = active.to_owned();
    let mut s = ShellState::new(Theme::default(), 1280.0, 720.0, 1.0)
        .with_settings(settings)
        .with_layouts_link(link);
    pump(&mut s, |s| s.layouts.entries.len() >= Builtin::ALL.len());
    (s, root)
}

/// Ticks until `done` holds.
fn pump(s: &mut ShellState, done: impl Fn(&ShellState) -> bool) {
    let start = Instant::now();
    while !done(s) {
        assert!(start.elapsed() < Duration::from_secs(10), "no answer");
        s.tick_hud_layouts(0);
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn screen(s: &ShellState) -> &HudScreen {
    match s.stack.top() {
        AppScreen::HudLayouts(screen) => screen,
        _ => panic!("the HUD layouts screen is not shown"),
    }
}

fn names(s: &ShellState) -> Vec<String> {
    screen(s).rows().iter().map(|r| r.name.clone()).collect()
}

#[test]
fn the_screen_opens_on_the_active_layout() {
    let (mut s, root) = shell("open", "builtin:skin");
    s.open_hud_layouts(0);
    assert_eq!(names(&s), ["stable", "skin"]);
    assert_eq!(screen(&s).active(), Some(1));
    assert_eq!(screen(&s).selected(), 1);
    // Opening again does not stack another one.
    s.open_hud_layouts(0);
    s.stack.navigate(Nav::Pop, 10_000_000_000);
    assert!(!matches!(s.stack.top(), AppScreen::HudLayouts(_)));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_unknown_active_id_shows_the_stable_layout_as_active() {
    let (mut s, root) = shell("unknown", "gone");
    s.open_hud_layouts(0);
    assert_eq!(screen(&s).active(), Some(0));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_duplicate_is_selected_and_listed_in_the_settings_but_not_made_active() {
    let (mut s, root) = shell("dup", "builtin:stable");
    s.open_hud_layouts(0);
    s.layouts_event(ScreenEvent::Duplicate(0));
    pump(&mut s, |s| s.layouts.entries.len() == 3);
    assert_eq!(names(&s), ["stable", "skin", "stable (copy)"]);
    assert_eq!(screen(&s).selected(), 2);
    assert_eq!(screen(&s).active(), Some(0));
    assert_eq!(s.settings.hud.layout, "builtin:stable");
    assert_eq!(
        s.rows.layouts(),
        [("stable-copy".to_owned(), "stable (copy)".to_owned())]
    );
    // The name is numbered when taken.
    s.layouts_event(ScreenEvent::Duplicate(0));
    pump(&mut s, |s| s.layouts.entries.len() == 4);
    assert!(names(&s).contains(&"stable (copy 2)".to_owned()));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn activating_saves_the_setting() {
    let (mut s, root) = shell("activate", "builtin:stable");
    s.open_hud_layouts(0);
    s.layouts_event(ScreenEvent::Activate(1));
    assert_eq!(s.settings.hud.layout, "builtin:skin");
    assert_eq!(screen(&s).active(), Some(1));
    assert_eq!(
        s.save_request.as_ref().map(|x| x.hud.layout.as_str()),
        Some("builtin:skin")
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn rename_changes_the_name_and_a_taken_name_is_refused() {
    let (mut s, root) = shell("rename", "builtin:stable");
    s.open_hud_layouts(0);
    s.layouts_event(ScreenEvent::Duplicate(0));
    pump(&mut s, |s| s.layouts.entries.len() == 3);
    s.layouts_event(ScreenEvent::Rename(2, "Mine".into()));
    pump(&mut s, |s| s.layouts.entries[2].name == "Mine");
    assert_eq!(names(&s)[2], "Mine");
    assert_eq!(s.rows.layouts()[0].1, "Mine");
    // The store refuses a name the screen did not catch.
    s.layouts_event(ScreenEvent::Rename(2, "SKIN".into()));
    pump(&mut s, |s| screen(s).message() == Some(Message::NameTaken));
    assert_eq!(names(&s)[2], "Mine");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn deleting_the_active_layout_falls_back_to_stable() {
    let (mut s, root) = shell("delete", "builtin:stable");
    s.open_hud_layouts(0);
    s.layouts_event(ScreenEvent::Duplicate(0));
    pump(&mut s, |s| s.layouts.entries.len() == 3);
    s.layouts_event(ScreenEvent::Activate(2));
    assert_eq!(s.settings.hud.layout, "stable-copy");
    s.save_request = None;
    s.layouts_event(ScreenEvent::Delete(2));
    pump(&mut s, |s| s.layouts.entries.len() == 2);
    assert_eq!(s.settings.hud.layout, "builtin:stable");
    assert_eq!(
        s.save_request.as_ref().map(|x| x.hud.layout.as_str()),
        Some("builtin:stable")
    );
    assert_eq!(screen(&s).active(), Some(0));
    assert!(s.rows.layouts().is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn deleting_another_layout_keeps_the_setting() {
    let (mut s, root) = shell("delete-other", "builtin:skin");
    s.open_hud_layouts(0);
    s.layouts_event(ScreenEvent::Duplicate(0));
    pump(&mut s, |s| s.layouts.entries.len() == 3);
    s.layouts_event(ScreenEvent::Delete(2));
    pump(&mut s, |s| s.layouts.entries.len() == 2);
    assert_eq!(s.settings.hud.layout, "builtin:skin");
    assert!(s.save_request.is_none());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_refused_action_shows_a_message_and_back_pops() {
    let (mut s, root) = shell("failed", "builtin:stable");
    s.open_hud_layouts(0);
    // A built-in cannot be deleted; the screen would not ask, the store says no anyway.
    s.layouts_event(ScreenEvent::Delete(0));
    pump(&mut s, |s| screen(s).message() == Some(Message::Failed));
    assert!(s.layouts.deleting.is_none());
    assert!(matches!(s.layouts_event(ScreenEvent::Back), Some(Nav::Pop)));
    let _ = std::fs::remove_dir_all(&root);
}

/// A shell whose songs folder has a `Skins/Cool` with a lazer HUD layout (ADR-0198).
fn shell_with_lazer_skin(tag: &str) -> (ShellState, std::path::PathBuf) {
    let (mut s, root) = shell(tag, "builtin:stable");
    let skin = root.join("Skins/Cool");
    std::fs::create_dir_all(&skin).unwrap();
    std::fs::create_dir_all(root.join("Skins/Plain")).unwrap();
    std::fs::write(
        skin.join("MainHUDComponents.json"),
        include_str!(
            "../../../../slam-formats/tests/data/lazer_hud/modified-classic-20260806.json"
        ),
    )
    .unwrap();
    s.settings.paths.songs = Some(root.join("Songs"));
    (s, root)
}

#[test]
fn choosing_a_skin_with_a_lazer_layout_offers_it_and_a_press_makes_it_active() {
    let (mut s, root) = shell_with_lazer_skin("lazer-offer");
    let mut editing = s.settings.clone();
    editing.skin.name = Some("Cool".into());
    s.editing = Some(editing);
    s.offer_lazer_layout();
    pump(&mut s, |s| s.layouts.lazer_offer.is_some());
    assert_eq!(s.toast.frame().variant, crate::import::TOAST_LAYOUT_OFFER);
    // Nothing changes before the press (ADR-0061).
    assert_eq!(s.settings.hud.layout, "builtin:stable");

    s.open_hud_layouts(0);
    assert_eq!(screen(&s).active(), Some(0));
    // Opening the screen closed the panel; its draft is the settings now.
    s.settings.skin.name = Some("Cool".into());
    s.editing = Some(s.settings.clone());
    s.settings_changed = false;
    assert!(s.accept_lazer_offer());
    // The open screen marks the row, and a play that is on is prepared again.
    assert_eq!(screen(&s).active(), Some(1));
    assert!(s.settings_changed);
    assert_eq!(s.settings.hud.layout, "builtin:skin");
    assert_eq!(s.editing.as_ref().unwrap().hud.layout, "builtin:skin");
    assert_eq!(
        s.save_request.as_ref().map(|x| x.hud.layout.as_str()),
        Some("builtin:skin")
    );
    // No copy is made.
    assert!(s.rows.layouts().is_empty());
    // The offer is used up.
    assert!(!s.accept_lazer_offer());
    // The layout follows the skin already: nothing to offer.
    s.offer_lazer_layout();
    s.layouts_link.send(Request::List);
    let before = s.layouts.entries.len();
    s.layouts.entries.clear();
    pump(&mut s, |s| s.layouts.entries.len() == before);
    assert!(s.layouts.lazer_offer.is_none());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_skin_without_a_lazer_layout_or_one_changed_since_is_not_offered() {
    let (mut s, root) = shell_with_lazer_skin("lazer-none");
    s.settings.skin.name = Some("Plain".into());
    s.offer_lazer_layout();
    // An answer for a skin no longer chosen is dropped.
    s.settings.skin.name = Some("Cool".into());
    s.offer_lazer_layout();
    s.settings.skin.name = Some("Plain".into());
    // Both requests are answered in order; a list request after them marks the end.
    s.layouts_link.send(Request::List);
    let before = s.layouts.entries.len();
    s.layouts.entries.clear();
    pump(&mut s, |s| s.layouts.entries.len() == before);
    assert!(s.layouts.lazer_offer.is_none());
    assert_ne!(s.toast.frame().variant, crate::import::TOAST_LAYOUT_OFFER);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_new_layout_draws_the_skin_and_a_copy_takes_its_sprites() {
    let (mut s, root) = shell("new", "builtin:stable");
    s.open_hud_layouts(0);
    s.layouts_event(ScreenEvent::New);
    pump(&mut s, |s| s.layouts.entries.len() == 3);
    assert_eq!(names(&s)[2], "New layout");
    assert_eq!(screen(&s).rows()[2].badge, Badge::SkinSprites);
    // The next one's name is numbered.
    s.layouts_event(ScreenEvent::New);
    pump(&mut s, |s| s.layouts.entries.len() == 4);
    s.layouts_event(ScreenEvent::Duplicate(0));
    pump(&mut s, |s| s.layouts.entries.len() == 5);
    let copy = screen(&s).selected();
    assert_eq!(names(&s)[copy], "stable (copy)");
    assert_eq!(screen(&s).rows()[copy].badge, Badge::Independent);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn showing_another_skin_leaves_the_settings_alone() {
    let (mut s, root) = shell_with_lazer_skin("shown");
    s.rows
        .swap_skins(&mut vec!["Cool".to_owned(), "Plain".to_owned()]);
    s.open_hud_layouts(0);
    // The default skin comes first in the list.
    s.layouts_event(ScreenEvent::PreviewSkin(1));
    pump(&mut s, |s| s.layouts.skin_elements.is_some());
    assert_eq!(s.shown_skin(), Some("Cool"));
    assert!(s.shown_options().skin.unwrap().ends_with("Skins/Cool"));
    assert_eq!(s.settings.skin.name, None);
    s.layouts_event(ScreenEvent::PreviewSkin(2));
    pump(&mut s, |s| s.layouts.skin_elements.is_none());
    // Opened again, the screen shows the settings' skin.
    s.stack.navigate(Nav::Pop, 0);
    s.stack.tick(10_000_000_000);
    s.open_hud_layouts(10_000_000_000);
    assert_eq!(s.shown_skin(), None);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn closed_the_screen_gives_the_settings_back_only_when_they_opened_it() {
    let (mut s, root) = shell("return", "builtin:stable");
    s.open_hud_layouts(0);
    s.back_to_settings = true;
    s.navigate_screens(Nav::Pop, 1_000_000_000);
    assert!(s.settings_open());
    s.close_settings(2_000_000_000);
    s.open_hud_layouts(3_000_000_000);
    s.navigate_screens(Nav::Pop, 4_000_000_000);
    assert!(!s.settings_open());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_music_starts_over_where_enough_of_the_beatmap_is_left() {
    assert_eq!(turn_point(60_000.0, 120_000.0), Some(60_000.0));
    assert_eq!(turn_point(-1.0, 100_000.0), Some(40_000.0));
    // The preview is near the last object, or after it.
    assert_eq!(turn_point(119_500.0, 120_000.0), Some(48_000.0));
    assert_eq!(turn_point(60_000.0, 30_000.0), Some(12_000.0));
    assert_eq!(turn_point(5_000.0, 12_000.0), Some(0.0));
    assert_eq!(turn_point(0.0, 2_000.0), None);
}
