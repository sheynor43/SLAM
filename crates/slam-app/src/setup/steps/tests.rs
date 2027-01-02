use std::fs;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use slam_text::FontRegistry;
use slam_ui::theme::Theme;
use slam_ui::welcome::{Action as Button, Block, Hit, Page, WelcomeContent};

use super::super::work::perform;
use super::*;
use crate::settings::Dirs;
use crate::setup::files::Payload;
use crate::setup::{APP_FOLDER, EXE, Record, installed};

struct Temp(PathBuf);

/// The registry branch of a test's Installed apps entry: the player's own is never touched.
#[cfg(windows)]
fn test_branch(root: &std::path::Path) -> String {
    let name = root.file_name().and_then(|n| n.to_str()).unwrap_or("slam");
    format!(r"Software\SLAM-test-{name}")
}

impl Drop for Temp {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            let branch: Vec<u16> = std::ffi::OsStr::new(&test_branch(&self.0))
                .encode_wide()
                .chain(Some(0))
                .collect();
            // SAFETY: a NUL-terminated path of the test's own key.
            unsafe {
                windows_sys::Win32::System::Registry::RegDeleteTreeW(
                    windows_sys::Win32::System::Registry::HKEY_CURRENT_USER,
                    branch.as_ptr(),
                )
            };
        }
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn env(name: &str) -> (Temp, Env) {
    let root = std::env::temp_dir().join(format!("slam-steps-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let source = root.join("SLAM-Setup");
    fs::write(&source, b"the game").unwrap();
    let dirs = Dirs {
        config: root.join("config/slam"),
        data: root.join("share/slam"),
        portable: false,
    };
    let env = Env {
        usual: dirs,
        payload: Payload::of(source),
        #[cfg(target_os = "linux")]
        places: crate::setup::links::linux::Places {
            data: root.join("share"),
            desktop: None,
            bin: Some(root.join("bin")),
            fuse: true,
        },
        #[cfg(windows)]
        places: crate::setup::links::windows::Places {
            start_menu: Some(root.join("Start Menu")),
            desktop: Some(root.join("Desktop")),
            uninstall: format!(r"{}\Uninstall", test_branch(&root)),
        },
    };
    (Temp(root), env)
}

fn start(env: &Env) -> Setup {
    let mut setup = Setup::new(env, env.usual.data.join(APP_FOLDER));
    setup.language = "ru";
    setup
}

/// Does what the thread would.
fn work(setup: &mut Setup, env: &Env) {
    for job in setup.take_jobs() {
        let answer = match job {
            Job::Check {
                folder,
                from,
                needed,
            } => {
                let checked = env.check(&folder, from.as_deref(), needed);
                Answer::Checked(folder, checked)
            }
            Job::Measure => Answer::Measured(super::super::data::size(&env.dirs(), &env.usual)),
            Job::Run(action) => {
                let done = perform(env, &action, &AtomicBool::new(false), &|_, _| {});
                Answer::Done(Some(done.map_err(Into::into)))
            }
        };
        setup.answered(answer);
    }
}

fn next(setup: &mut Setup, env: &Env) -> Option<Request> {
    let request = setup.event(WelcomeEvent::Next);
    work(setup, env);
    request
}

/// What the shortcuts come to where they can be made.
fn no_trouble() -> Option<Trouble> {
    (!cfg!(any(target_os = "linux", windows))).then_some(Trouble::Links)
}

fn install(env: &Env) -> Setup {
    let mut setup = start(env);
    assert_eq!(setup.screen, Screen::Language);
    next(&mut setup, env);
    next(&mut setup, env);
    assert_eq!(setup.screen, Screen::Folder);
    assert!(matches!(setup.checked, Some(Ok(_))));
    next(&mut setup, env);
    assert_eq!(setup.screen, Screen::Done(no_trouble()));
    setup
}

#[test]
fn an_install_ends_with_the_game_its_answers_and_its_place_known() {
    let (_temp, env) = env("install");
    let mut setup = install(&env);
    let exe = env.usual.data.join(APP_FOLDER).join(EXE);
    assert_eq!(fs::read(&exe).unwrap(), b"the game");
    let general = crate::settings::load(&env.usual.config.join("slam.toml"))
        .settings
        .general;
    assert_eq!(general.language.as_deref(), Some("ru"));
    assert_eq!(general.legal_accepted, legal::VERSION);
    assert_eq!(installed(&env.usual.config)[0].exe(), exe);
    assert_eq!(setup.event(WelcomeEvent::Back), Some(Request::Close));
    assert_eq!(setup.event(WelcomeEvent::Next), Some(Request::Start(exe)));
}

#[test]
fn simplified_chinese_is_selectable_and_remembered() {
    let (_temp, env) = env("zh-cn");
    let mut setup = start(&env);
    let localizer = Localizer::builtin().unwrap();
    let page = setup.page(&localizer);
    let Block::Options(options) = &page.blocks[1] else {
        panic!("language choices")
    };
    let chinese = options
        .iter()
        .find(|item| item.title == "简体中文")
        .unwrap();
    setup.event(WelcomeEvent::Control(chinese.id));
    assert_eq!(setup.language, "zh-CN");
    let file = env.usual.config.join(crate::settings::FILE_NAME);
    crate::settings::saver::write_setup_answers(&file, setup.language, legal::VERSION).unwrap();
    assert_eq!(Setup::new(&env, setup.usual_folder).language, "zh-CN");
}

#[test]
fn an_installed_game_is_offered_what_fits_its_version() {
    let (_temp, env) = env("found");
    install(&env);
    let setup = start(&env);
    assert_eq!(setup.screen, Screen::Found);
    assert_eq!(setup.choice, Choice::Reinstall);
    let folder = env.usual.data.join(APP_FOLDER);
    let mut record = Record::read(&folder).unwrap();
    record.version = "0.0.1".into();
    record.write(&folder).unwrap();
    let mut setup = start(&env);
    assert_eq!(setup.choice, Choice::Update);
    next(&mut setup, &env);
    assert_eq!(setup.screen, Screen::Done(None));
    assert_eq!(
        Record::read(&folder).unwrap().version,
        env!("CARGO_PKG_VERSION")
    );
    assert!(pages::is_newer("0.2.0", "0.2.0-alpha"));
    assert!(!pages::is_newer("0.1.0", "0.2.0"));
}

#[test]
fn a_move_leaves_nothing_behind_and_the_data_alone() {
    let (temp, env) = env("move");
    install(&env);
    let score = env.usual.data.join("scores/a.json");
    fs::create_dir_all(score.parent().unwrap()).unwrap();
    fs::write(&score, b"score").unwrap();
    let mut setup = start(&env);
    setup.event(WelcomeEvent::Control(CHOICES + 2));
    next(&mut setup, &env);
    assert_eq!(setup.screen, Screen::Move);
    // Not before a folder is chosen.
    next(&mut setup, &env);
    assert_eq!(setup.screen, Screen::Move);
    let disk = temp.0.join("disk");
    fs::create_dir_all(&disk).unwrap();
    fs::write(disk.join("other"), b"").unwrap();
    setup.picked(FolderPick::Chosen(disk.clone()));
    work(&mut setup, &env);
    next(&mut setup, &env);
    assert_eq!(setup.screen, Screen::Done(no_trouble()));
    assert!(disk.join("SLAM").join(EXE).is_file());
    assert!(!env.usual.data.join(APP_FOLDER).exists());
    assert!(score.is_file());
    let known = installed(&env.usual.config);
    assert_eq!(known.len(), 1);
    assert_eq!(known[0].folder, disk.join("SLAM"));
}

#[test]
fn a_removal_keeps_the_data_unless_told_otherwise() {
    for delete in [false, true] {
        let (_temp, env) = env(if delete { "remove-all" } else { "remove" });
        install(&env);
        let score = env.usual.data.join("scores/a.json");
        fs::create_dir_all(score.parent().unwrap()).unwrap();
        fs::write(&score, b"score").unwrap();
        let mut setup = start(&env);
        setup.event(WelcomeEvent::Control(CHOICES + 3));
        next(&mut setup, &env);
        assert_eq!(setup.screen, Screen::Remove);
        assert!(!setup.delete_data);
        if delete {
            setup.event(WelcomeEvent::Control(DELETE));
        }
        assert_eq!(next(&mut setup, &env), None);
        assert_eq!(setup.screen, Screen::Done(no_trouble()));
        assert!(!env.usual.data.join(APP_FOLDER).exists());
        assert_eq!(score.exists(), !delete);
        assert!(installed(&env.usual.config).is_empty());
        assert_eq!(setup.event(WelcomeEvent::Next), Some(Request::Close));
    }
}

#[test]
fn a_cancelled_work_goes_back_where_it_was_asked_for() {
    let (_temp, env) = env("cancel");
    let mut setup = start(&env);
    next(&mut setup, &env);
    next(&mut setup, &env);
    setup.event(WelcomeEvent::Next);
    assert_eq!(setup.screen, Screen::Work);
    assert_eq!(setup.event(WelcomeEvent::Close), None);
    setup.event(WelcomeEvent::Back);
    assert!(setup.take_cancel());
    setup.answered(Answer::Done(None));
    assert_eq!(setup.screen, Screen::Folder);
}

/// Every screen in all built-in languages: worded, inside the window, with the button it needs.
#[test]
fn every_screen_has_its_words_and_fits() {
    let (_temp, env) = env("screens");
    let localizer = Localizer::builtin().unwrap();
    let registry = Arc::new(FontRegistry::with_builtin());
    let theme = Theme::default();
    let look = |setup: &Setup| -> Page {
        localizer.set_language(setup.language).unwrap();
        let page = setup.page(&localizer);
        let text = format!("{page:?}");
        assert!(!text.contains("setup-"), "{text}");
        assert!(!text.contains("{ $"), "{text}");
        let content = WelcomeContent::new(&page, Arc::clone(&registry), &theme, 920.0, 580.0);
        assert!(content.text_bottom() <= 580.0, "{:?}", setup.screen);
        let pressed = content.place_of(Hit::Next).is_some();
        let wanted = !page.next.is_empty() && page.action != Button::Disabled;
        assert_eq!(pressed, wanted, "{:?}", setup.screen);
        page
    };
    let copy = Installed {
        folder: PathBuf::from("/mnt/a rather long name of a disk/games/SLAM"),
        record: Record {
            version: "0.0.1-alpha".into(),
            files: vec![EXE.into()],
            links: Links::default(),
        },
    };
    let refusals = [
        Refusal::Relative,
        Refusal::NotFolder,
        Refusal::ReadOnly,
        Refusal::Taken,
        Refusal::Full,
        Refusal::Same,
        Refusal::Data,
    ];
    for source in slam_ui::i18n::BUILTIN_LANGUAGES {
        let language = source.langid;
        let mut setup = start(&env);
        setup.language = language;
        setup.cards = 2;
        setup.has_desktop = true;
        look(&setup);
        setup.screen = Screen::Documents;
        for (tab, document) in legal::Document::ALL.into_iter().enumerate() {
            setup.document = tab;
            let source = legal::sections(document.text(language));
            for (index, expected) in source.iter().enumerate() {
                setup.section = index;
                let page = look(&setup);
                let Block::Document {
                    sections,
                    section,
                    text,
                    open,
                    ..
                } = &page.blocks[0]
                else {
                    panic!("document")
                };
                assert_eq!(*section, index);
                assert_eq!(sections[index], expected.heading);
                assert_eq!(text.len(), expected.text.len());
                assert!(open.1.is_empty());
                for [width, height] in [[920.0, 580.0], [644.0, 406.0]] {
                    let content =
                        WelcomeContent::new(&page, Arc::clone(&registry), &theme, width, height);
                    // Keep the document above the footer and the 42-unit buttons.
                    let end = content.place_of(Hit::Next).unwrap()[1];
                    assert!(
                        content.text_bottom() < end - 21.0 * height / 580.0,
                        "{language} {document:?} {index} at {width}x{height}"
                    );
                }
                for ((item, line), paragraph) in text.iter().zip(&expected.text) {
                    assert_eq!(*item, paragraph.item);
                    assert_eq!(*line, paragraph.text.replace("**", ""));
                }
            }
        }
        setup.screen = Screen::Folder;
        assert_eq!(look(&setup).action, Button::Disabled);
        for free in [u64::MAX, 5_000_000, 234_000_000_000, 1_250_000_000] {
            setup.checked = Some(Ok(free));
            assert_eq!(look(&setup).action, Button::Primary);
        }
        setup.folder = "/usr/share/a long folder name to be shown whole/SLAM".into();
        for refusal in refusals {
            setup.checked = Some(Err(refusal));
            assert_eq!(look(&setup).action, Button::Disabled);
        }
        setup.installed = Some(copy.clone());
        setup.screen = Screen::Found;
        for choice in ALL_CHOICES {
            setup.choice = choice;
            let page = look(&setup);
            assert!(matches!(&page.blocks[..], [Block::Options(items)] if items.len() == 4));
        }
        setup.screen = Screen::Move;
        for checked in [None, Some(Ok(1 << 40)), Some(Err(Refusal::Same))] {
            setup.checked = checked;
            look(&setup);
        }
        setup.screen = Screen::Remove;
        look(&setup);
        setup.data = Some(Size {
            files: 12_840,
            bytes: 2_100_000_000,
        });
        assert_eq!(look(&setup).action, Button::Hold);
        let actions = [
            Action::Install {
                folder: "/a/SLAM".into(),
                links: Links {
                    menu: true,
                    ..Links::default()
                },
                language: language.into(),
            },
            Action::Update(copy.clone()),
            Action::Move {
                from: copy.clone(),
                to: "/b".into(),
            },
            Action::Remove {
                from: copy.clone(),
                data: true,
            },
        ];
        for action in actions {
            setup.action = Some(action);
            setup.screen = Screen::Work;
            for step in [Step::Files, Step::Links, Step::Finish] {
                setup.at = (step, 0.5);
                look(&setup);
            }
            setup.busy = true;
            look(&setup);
            setup.busy = false;
            for trouble in [
                None,
                Some(Trouble::Links),
                Some(Trouble::Leftovers),
                Some(Trouble::Answers),
            ] {
                setup.screen = Screen::Done(trouble);
                look(&setup);
            }
            setup.screen = Screen::Failed(
                crate::failure::Failure::new("setup-error-conflict")
                    .with_argument("name", "测试.exe"),
            );
            let page = look(&setup);
            assert!(format!("{page:?}").contains("测试.exe"));
            setup.screen = Screen::Failed(std::io::Error::from_raw_os_error(13).into());
            look(&setup);
        }
    }
}

#[test]
fn a_removal_cancelled_in_the_queue_removes_nothing() {
    let (_temp, env) = env("cancel-remove");
    install(&env);
    let from = installed(&env.usual.config).remove(0);
    let exe = from.exe();
    let action = Action::Remove { from, data: true };
    let e = perform(&env, &action, &AtomicBool::new(true), &|_, _| {}).unwrap_err();
    assert!(super::super::files::is_cancel(&e));
    assert!(exe.is_file());
    assert!(env.usual.config.join("slam.toml").is_file());
}

#[test]
fn the_data_folder_does_not_take_the_game() {
    let (temp, env) = env("in-data");
    let data = &env.usual.data;
    fs::create_dir_all(data.join("scores")).unwrap();
    assert_eq!(env.check(data, None, 1), Err(Refusal::Data));
    assert_eq!(
        env.check(&data.join("scores/x"), None, 1),
        Err(Refusal::Data)
    );
    assert!(env.check(&data.join(APP_FOLDER), None, 1).is_ok());
    // Where the data was moved to neither.
    let moved = temp.0.join("disk/slam");
    fs::create_dir_all(&moved).unwrap();
    fs::create_dir_all(&env.usual.config).unwrap();
    let pointer = env.usual.config.join(crate::settings::dirs::POINTER);
    fs::write(&pointer, format!("{}\n", moved.display())).unwrap();
    assert_eq!(env.check(&moved, None, 1), Err(Refusal::Data));
    // Picked by hand, it means the usual place.
    let mut setup = start(&env);
    setup.screen = Screen::Folder;
    setup.picked(FolderPick::Chosen(data.clone()));
    assert_eq!(setup.folder, data.join(APP_FOLDER));
}

#[test]
fn a_move_onto_itself_is_refused_and_a_late_pick_ignored() {
    let (_temp, env) = env("onto-itself");
    install(&env);
    let from = installed(&env.usual.config).remove(0);
    let to = from.folder.clone();
    let exe = from.exe();
    let action = Action::Move {
        from,
        to: to.clone(),
    };
    perform(&env, &action, &AtomicBool::new(false), &|_, _| {}).unwrap_err();
    assert!(exe.is_file());
    let mut setup = start(&env);
    setup.screen = Screen::Work;
    let before = setup.folder.clone();
    setup.picked(FolderPick::Chosen("/elsewhere".into()));
    assert_eq!(setup.folder, before);
    assert!(setup.take_jobs().is_empty());
}

#[test]
fn data_on_a_disk_that_is_away_is_not_deleted() {
    let (temp, env) = env("away");
    install(&env);
    let pointer = env.usual.config.join(crate::settings::dirs::POINTER);
    let gone = temp.0.join("unplugged/slam");
    fs::write(&pointer, format!("{}\n", gone.display())).unwrap();
    let mut setup = start(&env);
    setup.event(WelcomeEvent::Control(DELETE));
    assert!(!setup.delete_data);
    let from = installed(&env.usual.config).remove(0);
    let action = Action::Remove { from, data: true };
    perform(&env, &action, &AtomicBool::new(false), &|_, _| {}).unwrap();
    assert!(pointer.is_file());
    assert!(env.usual.config.join("slam.toml").is_file());
}

#[cfg(unix)]
#[test]
fn a_game_that_cannot_be_removed_keeps_its_shortcuts() {
    use std::os::unix::fs::PermissionsExt;
    let (temp, env) = env("locked");
    install(&env);
    let from = installed(&env.usual.config).remove(0);
    let folder = from.folder.clone();
    let mode = |mode| fs::set_permissions(&folder, fs::Permissions::from_mode(mode)).unwrap();
    mode(0o555);
    // Root writes anywhere.
    if fs::write(folder.join("x"), b"").is_err() {
        let action = Action::Remove { from, data: false };
        perform(&env, &action, &AtomicBool::new(false), &|_, _| {}).unwrap_err();
        if cfg!(target_os = "linux") {
            assert!(temp.0.join("share/applications/slam.desktop").is_file());
        }
    }
    mode(0o755);
}
