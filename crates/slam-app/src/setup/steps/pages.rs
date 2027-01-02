//! The words and the layout of the installer's screens.

use std::path::Path;

use slam_text::Icon;
use slam_ui::i18n::{FluentArgs, Localizer};
use slam_ui::welcome::{
    Action as Button, Badge, Block, Choice as Item, Frame, Id, Mark, Page, PathField, PathState,
    Progress, Setting, Stage, Status, Tone, Value,
};

use super::super::files::Refusal;
use super::super::work::{Action, Step, Trouble};
use super::*;

struct Words<'a> {
    localizer: &'a Localizer,
    russian: bool,
}

impl Words<'_> {
    fn of(&self, key: &str) -> String {
        self.localizer.format(key, None).into_owned()
    }

    fn with(&self, key: &str, values: &[(&'static str, String)]) -> String {
        let mut args = FluentArgs::new();
        for (name, value) in values {
            args.set(*name, value.clone());
        }
        // The marks around a value would show as boxes in a path.
        self.localizer
            .format(key, Some(&args))
            .replace(['\u{2068}', '\u{2069}'], "")
    }

    fn size(&self, bytes: u64) -> String {
        let (key, n) = if bytes < 1_000_000_000 {
            ("setup-size-mb", bytes.div_ceil(1_000_000).to_string())
        } else {
            let tenths = bytes / 100_000_000;
            let n = if tenths >= 1000 {
                (tenths / 10).to_string()
            } else {
                let point = if self.russian { ',' } else { '.' };
                format!("{}{point}{}", tenths / 10, tenths % 10)
            };
            ("setup-size-gb", n)
        };
        self.with(key, &[("n", n)])
    }
}

/// `path` with the home folder as `~`.
fn shown(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) if cfg!(unix) => format!("~/{}", rest.display()),
        _ => path.display().to_string(),
    }
}

fn item(id: Id, mark: Mark, title: String, note: String, selected: bool) -> Item {
    Item {
        id,
        mark,
        title,
        note,
        badge: Badge::None,
        selected,
        enabled: true,
    }
}

/// How the installed version stands to the installer's.
pub(super) fn is_newer(ours: &str, installed: &str) -> bool {
    match (
        semver::Version::parse(ours),
        semver::Version::parse(installed),
    ) {
        (Ok(ours), Ok(installed)) => ours > installed,
        _ => true,
    }
}

pub(super) fn page(setup: &Setup, localizer: &Localizer) -> Page {
    let words = Words {
        localizer,
        russian: setup.language == "ru",
    };
    let version = env!("CARGO_PKG_VERSION").to_owned();
    let steps = |keys: &[&str]| keys.iter().map(|key| words.of(key)).collect::<Vec<_>>();
    let mut page = Page {
        frame: Frame::Installer,
        closable: setup.closable(),
        subtitle: words.of("setup-subtitle"),
        again: words.with("setup-version", &[("version", version.clone())]),
        back: words.of("setup-back"),
        next: words.of("setup-next"),
        ..Page::default()
    };
    // The rail follows what is being done.
    page.steps = match (&setup.screen, &setup.action) {
        (Screen::Move, _) | (_, Some(Action::Move { .. })) => steps(&[
            "setup-step-what",
            "setup-step-new-folder",
            "setup-step-move",
        ]),
        (Screen::Remove, _) | (_, Some(Action::Remove { .. })) => {
            steps(&["setup-step-what", "setup-step-remove"])
        }
        (Screen::Found, _) | (_, Some(Action::Update(_) | Action::Reinstall(_))) => {
            steps(&["setup-step-what", "setup-step-done"])
        }
        _ => steps(&[
            "setup-step-language",
            "setup-step-documents",
            "setup-step-folder",
            "setup-step-work",
        ]),
    };
    page.step = match setup.screen {
        Screen::Language | Screen::Found => 0,
        Screen::Documents | Screen::Move | Screen::Remove => 1,
        Screen::Folder => 2,
        Screen::Work | Screen::Failed(_) => page.steps.len() - 1,
        Screen::Done(_) => page.steps.len(),
    };
    match &setup.screen {
        Screen::Language => language(setup, &words, &mut page),
        Screen::Documents => documents(setup, &words, &mut page),
        Screen::Folder => folder(setup, &words, &mut page),
        Screen::Found => found(setup, &words, &version, &mut page),
        Screen::Move => {
            page.title = words.of("setup-move-title");
            page.lead = words.of("setup-move-lead");
            page.next = words.of("setup-found-move");
            if let Some(copy) = &setup.installed {
                page.blocks
                    .push(Block::Caption(words.of("setup-move-now"), Badge::None));
                page.blocks.push(Block::Path(PathField {
                    text: shown(&copy.folder, setup.home.as_deref()),
                    state: PathState::Shown,
                    button: None,
                }));
            }
            place(setup, &words, "setup-step-new-folder", &mut page);
        }
        Screen::Remove => remove(setup, &words, &mut page),
        Screen::Work => work(setup, &words, &mut page),
        Screen::Done(trouble) => done(setup, *trouble, &words, &mut page),
        Screen::Failed(e) => {
            page.title = words.of("setup-failed-title");
            page.lead = words.of("setup-failed-lead");
            page.blocks = vec![Block::Message {
                tone: Tone::Error,
                title: words.of("setup-failed"),
                note: e.clone(),
            }];
            page.next = words.of("setup-back");
            page.back.clear();
        }
    }
    page
}

fn language(setup: &Setup, words: &Words<'_>, page: &mut Page) {
    page.title = words.of("setup-title");
    page.lead = words.of("setup-language-lead");
    let one = |id, mark: &str, name: &str| {
        item(
            id,
            Mark::Text(mark.to_uppercase()),
            words.of(&format!("setup-language-{name}")),
            words.of(&format!("setup-language-{name}-note")),
            setup.language == name,
        )
    };
    page.blocks = vec![
        Block::Caption(words.of("setup-language"), Badge::None),
        Block::Options(vec![
            one(RUSSIAN, "ru", "ru"),
            one(ENGLISH, "en", "en"),
            one(SIMPLIFIED_CHINESE, "zh", "zh-CN"),
        ]),
    ];
    page.back.clear();
}

fn documents(setup: &Setup, words: &Words<'_>, page: &mut Page) {
    page.title = words.of("setup-documents-title");
    page.lead = words.of("setup-documents-lead");
    page.next = words.of("setup-documents-next");
    let sections = legal::sections(legal::Document::ALL[setup.document].text(setup.language));
    let section = setup.section.min(sections.len().saturating_sub(1));
    let text = sections.get(section).map_or(Vec::new(), |section| {
        let text = section.text.iter();
        text.map(|p| (p.item, p.text.replace("**", ""))).collect()
    });
    page.blocks = vec![Block::Document {
        tabs: vec![
            words.of("welcome-document-privacy"),
            words.of("welcome-document-agreement"),
        ],
        tab: setup.document,
        sections: sections.iter().map(|s| s.heading.to_owned()).collect(),
        section,
        text,
        open: (0, String::new()),
    }];
}

/// The folder's field, and whether it will do.
fn place(setup: &Setup, words: &Words<'_>, caption: &str, page: &mut Page) {
    let home = setup.home.as_deref();
    let refused = match setup.checked {
        Some(Err(refusal)) => Some(refusal),
        _ => None,
    };
    page.blocks
        .push(Block::Caption(words.of(caption), Badge::None));
    page.blocks.push(Block::Path(PathField {
        text: shown(&setup.folder, home),
        state: if refused.is_some() {
            PathState::Error
        } else {
            PathState::Usual
        },
        button: Some((CHOOSE, words.of("setup-folder-choose"))),
    }));
    let needed = ("needed", words.size(setup.needed));
    page.action = Button::Disabled;
    match setup.checked {
        Some(Ok(free)) => {
            page.action = Button::Primary;
            page.blocks.push(Block::Status(Status {
                badge: Badge::Good(words.of("setup-folder-fits")),
                text: if free == u64::MAX {
                    words.with("setup-folder-needs", &[needed])
                } else {
                    let free = ("free", words.size(free));
                    words.with("setup-folder-room", &[needed, free])
                },
            }));
        }
        Some(Err(refusal)) => {
            let key = match refusal {
                Refusal::Relative => "setup-folder-relative",
                Refusal::NotFolder => "setup-folder-not-folder",
                Refusal::ReadOnly => "setup-folder-read-only",
                Refusal::Taken => "setup-folder-taken",
                Refusal::Full => "setup-folder-full",
                Refusal::Same => "setup-folder-same",
                Refusal::Data => "setup-folder-data",
            };
            page.blocks.push(Block::Message {
                tone: Tone::Error,
                title: words.of(key),
                note: words.with(&format!("{key}-note"), &[needed]),
            });
            if setup.screen == Screen::Folder && setup.folder != setup.usual_folder {
                let usual = ("folder", shown(&setup.usual_folder, home));
                page.blocks.push(Block::Button(
                    USUAL,
                    words.with("setup-folder-usual", &[usual]),
                ));
            }
        }
        None => {}
    }
}

fn folder(setup: &Setup, words: &Words<'_>, page: &mut Page) {
    page.title = words.of("setup-folder-title");
    page.lead = words.of("setup-folder-lead");
    page.next = words.of("setup-install");
    place(setup, words, "setup-folder", page);
    if matches!(setup.checked, Some(Err(_))) {
        return;
    }
    let toggle = |id, label: &str, note: &str, on| Setting {
        id,
        label: words.of(label),
        note: if note.is_empty() {
            String::new()
        } else {
            words.of(note)
        },
        value: Value::Toggle(on),
    };
    let links = setup.links;
    let mut rows = vec![if cfg!(windows) {
        toggle(
            MENU,
            "setup-menu-windows",
            "setup-menu-windows-note",
            links.menu,
        )
    } else {
        toggle(MENU, "setup-menu", "setup-menu-note", links.menu)
    }];
    if setup.has_desktop {
        rows.push(toggle(DESKTOP, "setup-desktop", "", links.desktop));
    }
    if cfg!(target_os = "linux") {
        rows.push(toggle(
            COMMAND,
            "setup-command",
            "setup-command-note",
            links.command,
        ));
        if setup.cards > 1 {
            rows.push(toggle(
                GPU,
                "setup-gpu",
                "setup-gpu-note",
                links.discrete_gpu,
            ));
        }
    }
    page.blocks
        .push(Block::Settings(vec![(String::new(), rows)]));
}

fn found(setup: &Setup, words: &Words<'_>, version: &str, page: &mut Page) {
    let Some(copy) = &setup.installed else {
        return;
    };
    let there = copy.record.version.as_str();
    let newer = is_newer(version, there);
    page.title = words.of("setup-found-title");
    page.lead = words.with(
        "setup-found-lead",
        &[
            ("folder", shown(&copy.folder, setup.home.as_deref())),
            ("version", there.to_owned()),
        ],
    );
    let version = [("version", version.to_owned())];
    let items = ALL_CHOICES.iter().enumerate().filter_map(|(i, choice)| {
        let (icon, title, note) = match choice {
            Choice::Update if there == version[0].1 => return None,
            Choice::Update => (
                if newer { Icon::ChevronUp } else { Icon::Reset },
                words.with(
                    if newer {
                        "setup-found-update"
                    } else {
                        "setup-found-older"
                    },
                    &version,
                ),
                "setup-found-update-note",
            ),
            Choice::Reinstall => (
                Icon::Reset,
                words.of("setup-found-reinstall"),
                "setup-found-reinstall-note",
            ),
            Choice::Move => (
                Icon::ChevronRight,
                words.of("setup-found-move"),
                "setup-found-move-note",
            ),
            Choice::Remove => (
                Icon::Trash,
                words.of("setup-found-remove"),
                "setup-found-remove-note",
            ),
        };
        let mut item = item(
            CHOICES + i as Id,
            Mark::Icon(icon),
            title,
            words.of(note),
            setup.choice == *choice,
        );
        if *choice == Choice::Update && newer {
            item.badge = Badge::New(words.of("setup-found-new"));
        }
        Some(item)
    });
    page.blocks = vec![Block::Options(items.collect())];
    page.skip = words.of("setup-found-another");
    page.back.clear();
    page.next = words.of(match setup.choice {
        Choice::Update if newer => "setup-do-update",
        Choice::Update => "setup-do-older",
        Choice::Reinstall => "setup-found-reinstall",
        Choice::Move | Choice::Remove => "setup-next",
    });
}

fn remove(setup: &Setup, words: &Words<'_>, page: &mut Page) {
    page.title = words.of("setup-remove-title");
    page.lead = words.of("setup-remove-lead");
    let delete = match setup.data {
        Some(data) => words.with(
            "setup-remove-delete-size",
            &[
                ("files", data.files.to_string()),
                ("size", words.size(data.bytes)),
            ],
        ),
        None => words.of("setup-remove-delete-note"),
    };
    let mut items = vec![item(
        KEEP,
        Mark::Icon(Icon::Check),
        words.of("setup-remove-keep"),
        words.of("setup-remove-keep-note"),
        !setup.delete_data,
    )];
    if !setup.data_is_away {
        items.push(item(
            DELETE,
            Mark::Icon(Icon::Trash),
            words.of("setup-remove-delete"),
            delete,
            setup.delete_data,
        ));
    }
    page.blocks = vec![
        Block::Caption(words.of("setup-remove-data"), Badge::None),
        Block::Options(items),
        Block::Note(words.of(if setup.data_is_away {
            "setup-remove-away"
        } else {
            "setup-remove-note"
        })),
    ];
    page.action = Button::Hold;
    page.next = words.of("setup-remove-hold");
}

fn work(setup: &Setup, words: &Words<'_>, page: &mut Page) {
    page.next.clear();
    page.back = words.of("setup-cancel");
    if setup.busy {
        page.title = words.of("setup-busy-title");
        page.lead = words.of("setup-busy-lead");
        page.blocks = vec![Block::Message {
            tone: Tone::Warning,
            title: words.of("setup-busy"),
            note: words.of("setup-busy-note"),
        }];
        return;
    }
    let (title, order) = match &setup.action {
        Some(Action::Update(_) | Action::Reinstall(_)) => (
            "setup-work-update",
            [Step::Files, Step::Links, Step::Finish],
        ),
        Some(Action::Move { .. }) => ("setup-work-move", [Step::Files, Step::Links, Step::Finish]),
        Some(Action::Remove { .. }) => (
            "setup-work-remove",
            [Step::Links, Step::Files, Step::Finish],
        ),
        _ => (
            "setup-work-install",
            [Step::Files, Step::Links, Step::Finish],
        ),
    };
    page.title = words.of(title);
    page.lead = words.of("setup-work-lead");
    let name = |step| {
        words.of(match step {
            Step::Files => "setup-work-files",
            Step::Links => "setup-work-links",
            Step::Finish => "setup-work-finish",
        })
    };
    let (step, done) = setup.at;
    let at = order.iter().position(|s| *s == step).unwrap_or(0);
    // Once the files are there the rest takes no time.
    let done = if at > 0 { 1.0 } else { done.clamp(0.0, 1.0) };
    page.blocks = vec![Block::Progress(Progress {
        title: name(step),
        done,
        percent: format!("{}%", (done * 100.0) as u32),
        stages: order
            .iter()
            .enumerate()
            .map(|(i, step)| {
                let stage = match i.cmp(&at) {
                    std::cmp::Ordering::Less => Stage::Done,
                    std::cmp::Ordering::Equal => Stage::Running,
                    std::cmp::Ordering::Greater => Stage::Waiting,
                };
                (stage, name(*step))
            })
            .collect(),
    })];
}

fn done(setup: &Setup, trouble: Option<Trouble>, words: &Words<'_>, page: &mut Page) {
    let (title, lead) = match &setup.action {
        Some(Action::Update(_) | Action::Reinstall(_)) => ("setup-done-update", "setup-done-lead"),
        Some(Action::Move { .. }) => ("setup-done-move", "setup-done-lead"),
        Some(Action::Remove { data: true, .. }) => {
            ("setup-done-remove", "setup-done-remove-all-lead")
        }
        Some(Action::Remove { .. }) => ("setup-done-remove", "setup-done-remove-lead"),
        _ => ("setup-done-install", "setup-done-install-lead"),
    };
    page.title = words.of(title);
    let mut lines = Vec::new();
    let exe = setup.installed_exe();
    if let Some(folder) = exe.as_deref().and_then(Path::parent) {
        lines.push(shown(folder, setup.home.as_deref()));
    }
    match trouble {
        None => {
            page.lead = words.of(lead);
            let menu = matches!(&setup.action, Some(Action::Install { links, .. }) if links.menu);
            if menu {
                lines.push(words.of(if cfg!(windows) {
                    "setup-done-menu-windows"
                } else {
                    "setup-done-menu"
                }));
            }
        }
        Some(trouble) => {
            page.lead = words.of(match trouble {
                Trouble::Links => "setup-trouble-links",
                Trouble::Leftovers => "setup-trouble-leftovers",
                Trouble::Answers => "setup-trouble-answers",
            });
        }
    }
    page.blocks = vec![Block::Finale {
        title: words.of("setup-done"),
        lines,
    }];
    if exe.is_some() {
        page.back = words.of("setup-done-later");
        page.next = words.of("setup-done-open");
    } else {
        page.back.clear();
        page.next = words.of("setup-done-close");
    }
}
