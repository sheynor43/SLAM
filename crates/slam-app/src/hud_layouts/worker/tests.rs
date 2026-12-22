use std::time::{Duration, Instant};

use std::sync::Arc;

use slam_text::FontRegistry;
use slam_ui::theme::Theme;

use super::*;
use crate::hud_layouts::LayoutId;

fn store(tag: &str) -> (LayoutStore, std::path::PathBuf) {
    let root =
        std::env::temp_dir().join(format!("slam-layouts-worker-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    (LayoutStore::new(root.join("hud-layouts")), root)
}

fn id(s: &str) -> LayoutId {
    LayoutId::parse(s).unwrap()
}

fn names(reply: &Reply) -> Vec<String> {
    match reply {
        Reply::Listed { entries, .. } => entries.iter().map(|e| e.name.clone()).collect(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_duplicate_is_listed_and_selected() {
    let (store, root) = store("dup");
    let reply = handle(
        &store,
        Request::Duplicate {
            from: id("builtin:stable"),
            name: "Mine".into(),
            skin: SkinRef::default(),
            sprites: false,
        },
    );
    assert_eq!(names(&reply), ["stable", "skin", "Mine"]);
    let Reply::Listed { select, .. } = reply else {
        unreachable!()
    };
    assert_eq!(select, Some(id("mine")));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn rename_and_delete_answer_with_the_new_list() {
    let (store, root) = store("rd");
    let a = store.duplicate(&id("builtin:stable"), "a").unwrap();
    store.duplicate(&id("builtin:stable"), "b").unwrap();
    let reply = handle(
        &store,
        Request::Rename {
            id: a.clone(),
            name: "z".into(),
        },
    );
    assert_eq!(names(&reply), ["stable", "skin", "b", "z"]);
    assert_eq!(
        handle(
            &store,
            Request::Rename {
                id: a.clone(),
                name: "B".into()
            }
        ),
        Reply::NameTaken
    );
    let reply = handle(&store, Request::Delete(a.clone()));
    assert_eq!(names(&reply), ["stable", "skin", "b"]);
    assert_eq!(handle(&store, Request::Delete(a)), Reply::Failed);
    assert_eq!(
        handle(&store, Request::Delete(id("builtin:stable"))),
        Reply::Failed
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_thread_answers_in_order() {
    let (store, root) = store("thread");
    let registry = Arc::new(FontRegistry::with_builtin());
    let dropdown: LayoutDropdown = Box::new(move |own| {
        let options: Vec<String> = own.iter().map(|(_, name)| name.clone()).collect();
        DropdownView::new(Arc::clone(&registry), Theme::default(), &options)
    });
    let (link, mut views) = LayoutsLink::spawn(store, dropdown).unwrap();
    assert!(link.is_running());
    link.send(Request::List);
    link.send(Request::Duplicate {
        from: id("builtin:stable"),
        name: "Copy".into(),
        skin: SkinRef::default(),
        sprites: false,
    });
    let mut replies = Vec::new();
    let start = Instant::now();
    while replies.len() < 2 && start.elapsed() < Duration::from_secs(10) {
        match link.poll() {
            Some(r) => replies.push(r),
            None => std::thread::sleep(Duration::from_millis(2)),
        }
    }
    assert_eq!(replies.len(), 2);
    assert_eq!(names(&replies[0]).len(), 2);
    assert_eq!(names(&replies[1]).len(), 3);
    // The first list has no own layouts and the second one copy: two dropdowns, and the
    // newest is the one taken.
    let start = Instant::now();
    let mut view = None;
    while view.is_none() && start.elapsed() < Duration::from_secs(10) {
        view = views.take();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(view.is_some());
    views.give_back(view.unwrap());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_link_without_a_thread_does_nothing() {
    let link = LayoutsLink::none();
    link.send(Request::List);
    assert!(!link.is_running());
    assert_eq!(link.poll(), None);
}

#[test]
fn export_answers_with_the_file() {
    let (store, root) = store("export");
    let reply = handle(
        &store,
        Request::Export {
            id: id("builtin:stable"),
            title: "SLAM".into(),
            skin: SkinRef::default(),
        },
    );
    assert_eq!(reply, Reply::Exported(root.join("exports/SLAM.slamhud")));
    assert!(root.join("exports/SLAM.slamhud").is_file());
    let missing = handle(
        &store,
        Request::Export {
            id: id("gone"),
            title: "gone".into(),
            skin: SkinRef::default(),
        },
    );
    assert_eq!(missing, Reply::Failed);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_skin_with_a_lazer_layout_is_offered_and_copied() {
    let (store, root) = store("lazer");
    let skin = root.join("Skins/Cool");
    std::fs::create_dir_all(&skin).unwrap();
    let offer = Request::OfferLazer {
        dir: skin.clone(),
        skin: "Cool".into(),
    };
    assert_eq!(handle(&store, offer.clone()), Reply::NoLazerLayout);
    std::fs::write(
        skin.join("MainHUDComponents.json"),
        include_str!("../../../../slam-formats/tests/data/lazer_hud/classic-layout-version-0.json"),
    )
    .unwrap();
    assert_eq!(
        handle(&store, offer),
        Reply::LazerOffer {
            skin: "Cool".into(),
        }
    );
    // A copy of the skin's layout has the skin's elements (ADR-0252).
    let Reply::Listed { entries, select } = handle(
        &store,
        Request::Duplicate {
            from: id("builtin:skin"),
            name: "Cool".into(),
            skin: SkinRef {
                dir: Some(skin.clone()),
                profile: None,
            },
            sprites: false,
        },
    ) else {
        panic!("not duplicated");
    };
    let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["stable", "skin", "Cool"]);
    let copy = select.unwrap();
    assert_eq!(entries[2].id, copy);
    assert_eq!(
        store.load(&copy).unwrap().gameplay,
        crate::hud_layouts::lazer::of_skin(&skin).unwrap().gameplay
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_results_section_of_a_layout_is_read() {
    let (store, root) = store("results");
    let Reply::Listed { select, .. } = handle(
        &store,
        Request::Duplicate {
            from: id("builtin:stable"),
            name: "Mine".into(),
            skin: SkinRef::default(),
            sprites: false,
        },
    ) else {
        panic!("not duplicated")
    };
    let mine = select.unwrap();
    let mut layout = store.load(&mine).unwrap();
    layout.results.truncate(1);
    layout.results[0].alpha = 0.5;
    store.save(&mine, &layout).unwrap();
    let Reply::Results { id: read, section } = handle(&store, Request::Results(mine.clone()))
    else {
        panic!("no section")
    };
    assert_eq!(read, mine);
    assert_eq!(section, layout.results);
    // A layout that is gone reads as stable's.
    let Reply::Results { section, .. } = handle(&store, Request::Results(id("gone"))) else {
        panic!("no section")
    };
    assert_eq!(
        section,
        slam_ui::hud_layout::Builtin::Stable.layout().results
    );
    let _ = std::fs::remove_dir_all(&root);
}
