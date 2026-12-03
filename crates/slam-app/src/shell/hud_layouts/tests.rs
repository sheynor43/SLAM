use std::time::{Duration, Instant};

use slam_text::FontRegistry;
use slam_ui::hud_layouts_screen::Message;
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
    settings.general.transitions = slam_ui::screen::TransitionStyle::Simple;
    settings.hud.layout = active.to_owned();
    let mut s = ShellState::new(Theme::default(), 1280.0, 720.0, 1.0)
        .with_settings(settings)
        .with_layouts_link(link);
    pump(&mut s, |s| s.layouts.entries.len() >= 3);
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

fn screen(s: &ShellState) -> &LayoutsScreen {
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
    let (mut s, root) = shell("open", "builtin:lazer");
    s.open_hud_layouts(0);
    assert_eq!(names(&s), ["stable", "lazer", "slam"]);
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
    s.layouts_event(LayoutsEvent::Duplicate(0));
    pump(&mut s, |s| s.layouts.entries.len() == 4);
    assert_eq!(names(&s), ["stable", "lazer", "slam", "stable (copy)"]);
    assert_eq!(screen(&s).selected(), 3);
    assert_eq!(screen(&s).active(), Some(0));
    assert_eq!(s.settings.hud.layout, "builtin:stable");
    assert_eq!(
        s.rows.layouts(),
        [("stable-copy".to_owned(), "stable (copy)".to_owned())]
    );
    // The name is numbered when taken.
    s.layouts_event(LayoutsEvent::Duplicate(0));
    pump(&mut s, |s| s.layouts.entries.len() == 5);
    assert!(names(&s).contains(&"stable (copy 2)".to_owned()));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn activating_saves_the_setting() {
    let (mut s, root) = shell("activate", "builtin:stable");
    s.open_hud_layouts(0);
    s.layouts_event(LayoutsEvent::Activate(2));
    assert_eq!(s.settings.hud.layout, "builtin:slam");
    assert_eq!(screen(&s).active(), Some(2));
    assert_eq!(
        s.save_request.as_ref().map(|x| x.hud.layout.as_str()),
        Some("builtin:slam")
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn rename_changes_the_name_and_a_taken_name_is_refused() {
    let (mut s, root) = shell("rename", "builtin:stable");
    s.open_hud_layouts(0);
    s.layouts_event(LayoutsEvent::Duplicate(0));
    pump(&mut s, |s| s.layouts.entries.len() == 4);
    s.layouts_event(LayoutsEvent::Rename(3, "Mine".into()));
    pump(&mut s, |s| s.layouts.entries[3].name == "Mine");
    assert_eq!(names(&s)[3], "Mine");
    assert_eq!(s.rows.layouts()[0].1, "Mine");
    // The store refuses a name the screen did not catch.
    s.layouts_event(LayoutsEvent::Rename(3, "LAZER".into()));
    pump(&mut s, |s| screen(s).message() == Some(Message::NameTaken));
    assert_eq!(names(&s)[3], "Mine");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn deleting_the_active_layout_falls_back_to_stable() {
    let (mut s, root) = shell("delete", "builtin:stable");
    s.open_hud_layouts(0);
    s.layouts_event(LayoutsEvent::Duplicate(0));
    pump(&mut s, |s| s.layouts.entries.len() == 4);
    s.layouts_event(LayoutsEvent::Activate(3));
    assert_eq!(s.settings.hud.layout, "stable-copy");
    s.save_request = None;
    s.layouts_event(LayoutsEvent::Delete(3));
    pump(&mut s, |s| s.layouts.entries.len() == 3);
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
    let (mut s, root) = shell("delete-other", "builtin:lazer");
    s.open_hud_layouts(0);
    s.layouts_event(LayoutsEvent::Duplicate(0));
    pump(&mut s, |s| s.layouts.entries.len() == 4);
    s.layouts_event(LayoutsEvent::Delete(3));
    pump(&mut s, |s| s.layouts.entries.len() == 3);
    assert_eq!(s.settings.hud.layout, "builtin:lazer");
    assert!(s.save_request.is_none());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_refused_action_shows_a_message_and_back_pops() {
    let (mut s, root) = shell("failed", "builtin:stable");
    s.open_hud_layouts(0);
    // A built-in cannot be deleted; the screen would not ask, the store says no anyway.
    s.layouts_event(LayoutsEvent::Delete(0));
    pump(&mut s, |s| screen(s).message() == Some(Message::Failed));
    assert!(s.layouts.deleting.is_none());
    assert!(matches!(
        s.layouts_event(LayoutsEvent::Back),
        Some(Nav::Pop)
    ));
    let _ = std::fs::remove_dir_all(&root);
}
