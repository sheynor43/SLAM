//! The installer's window in every state, with sample texts, for the previews (ADR-0284).

use slam_text::Icon;
use slam_ui::welcome::{
    Action, Badge, Block, Choice, Frame, Mark, Page, PathField, PathState, Progress, Setting,
    Stage, Status, Tone, Value,
};

/// The names of the previews, in the order of their numbers.
pub(super) const NAMES: [&str; 11] = [
    "installer-01-language",
    "installer-02-documents",
    "installer-03-folder",
    "installer-04-progress",
    "installer-05-done",
    "installer-06-found",
    "installer-07-move",
    "installer-08-remove",
    "installer-09-busy",
    "installer-10-no-rights",
    "installer-11-folder-windows",
];

const PATH: &str = "~/.local/share/slam/app";

fn option(id: u16, mark: Mark, title: &str, note: &str, selected: bool) -> Choice {
    Choice {
        id,
        mark,
        title: title.into(),
        note: note.into(),
        badge: Badge::None,
        selected,
        enabled: true,
    }
}

/// The page of state `index` in `language` (`ru`, else English).
pub(super) fn page(index: usize, language: &str) -> Page {
    let ru = language == "ru";
    let t = |en: &'static str, russian: &'static str| if ru { russian } else { en };
    let texts = |all: &[&str]| all.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    let install = || {
        texts(&[
            t("Language", "Язык"),
            t("Documents", "Документы"),
            t("Folder and shortcuts", "Папка и ярлыки"),
            t("Installation", "Установка"),
        ])
    };
    let what = t("What to do", "Что сделать");
    let done = t("Done", "Готово");
    let caption = |en, russian| Block::Caption(t(en, russian).into(), Badge::None);
    let path = |text: &str, state: PathState| {
        Block::Path(PathField {
            text: text.into(),
            state,
            button: (state != PathState::Shown).then(|| (1, t("Choose", "Выбрать").into())),
        })
    };
    let fits = |free_en, free_ru| {
        Block::Status(Status {
            badge: Badge::Good(t("fits", "подходит").into()),
            text: t(free_en, free_ru).into(),
        })
    };
    let toggle = |id, en, russian, note_en, note_ru, on| Setting {
        id,
        label: t(en, russian).into(),
        note: t(note_en, note_ru).into(),
        value: Value::Toggle(on),
    };
    let mut page = Page {
        step: 0,
        steps: install(),
        frame: Frame::Installer,
        closable: true,
        action: Action::Primary,
        subtitle: t("Setup", "Установка").into(),
        again: t("Version 0.2.0-alpha", "Версия 0.2.0-alpha").into(),
        title: String::new(),
        lead: String::new(),
        blocks: Vec::new(),
        skip: String::new(),
        back: t("Back", "Назад").into(),
        next: t("Next", "Дальше").into(),
    };
    let folder_title = t("Where to install", "Куда установить");
    let folder_lead = t(
        "Any folder you can write to will do. Another drive too.",
        "Подойдёт любая папка, в которую вы можете писать. Другой диск тоже.",
    );
    match index {
        0 => {
            let localizer = slam_ui::i18n::Localizer::builtin().expect("built-in languages");
            localizer.set_language(language).expect("preview language");
            let text = |key: &str| localizer.format(key, None).into_owned();
            page.title = text("setup-title");
            page.lead = text("setup-language-lead");
            page.subtitle = text("setup-subtitle");
            let mut args = slam_ui::i18n::FluentArgs::new();
            args.set("version", env!("CARGO_PKG_VERSION"));
            page.again = localizer
                .format("setup-version", Some(&args))
                .replace(['\u{2068}', '\u{2069}'], "");
            page.next = text("setup-next");
            page.steps = [
                "setup-step-language",
                "setup-step-documents",
                "setup-step-folder",
                "setup-step-work",
            ]
            .map(text)
            .into();
            page.blocks = vec![
                Block::Caption(text("setup-language"), Badge::None),
                Block::Options(crate::i18n::language_choices(&localizer, language, 10)),
            ];
            page.back.clear();
        }
        1 => {
            page.step = 1;
            page.title = t("Privacy and agreement", "Конфиденциальность и соглашение").into();
            page.lead = t(
                "Short and in plain words. The game will not ask again.",
                "Коротко и простыми словами. Игра потом не спросит второй раз.",
            )
            .into();
            page.blocks = vec![Block::Document {
                tabs: texts(&[
                    t("Privacy", "Конфиденциальность"),
                    t("Agreement", "Соглашение"),
                ]),
                tab: 1,
                sections: texts(&[
                    t("What this is", "Что это"),
                    t("Free software", "Свободная программа"),
                    t("Rules of use", "Правила использования"),
                    t("Beatmaps, skins and music", "Карты, скины и музыка"),
                    t("No warranty", "Без гарантий"),
                    t("Not affiliated with osu!", "Не связано с osu!"),
                    t("Changes", "Изменения"),
                ]),
                section: 1,
                text: vec![
                    (
                        false,
                        t(
                            "SLAM is distributed under the GNU General Public License, version 3 or later. You may run the program for any purpose, study it, change it and share it under the terms of that license.",
                            "SLAM распространяется по лицензии GNU General Public License версии 3 или новее. Вы можете запускать программу для любых целей, изучать её, менять и делиться ею на условиях этой лицензии.",
                        )
                        .into(),
                    ),
                    (
                        false,
                        t(
                            "Nothing here takes those rights away or adds terms to them. Where this text disagrees with the license, the license is right.",
                            "Ничто здесь не отнимает этих прав и не добавляет к ним условий. Если этот текст расходится с лицензией, права лицензия.",
                        )
                        .into(),
                    ),
                ],
                open: (0, String::new()),
            }];
            page.next = t("Accept and continue", "Принять и дальше").into();
        }
        2 | 10 => {
            let windows = index == 10;
            page.step = 2;
            page.title = folder_title.into();
            page.lead = folder_lead.into();
            let folder = if windows {
                r"C:\Users\player\AppData\Local\Programs\SLAM"
            } else {
                PATH
            };
            let switches = if windows {
                vec![
                    toggle(
                        20,
                        "In the Start menu",
                        "В меню «Пуск»",
                        "Windows search will find it",
                        "Найдётся поиском Windows",
                        true,
                    ),
                    toggle(21, "On the desktop", "На рабочем столе", "", "", true),
                ]
            } else {
                vec![
                    toggle(
                        20,
                        "In the applications menu",
                        "В меню приложений",
                        "With its icon, search finds it",
                        "Со значком, найдётся поиском",
                        true,
                    ),
                    toggle(21, "On the desktop", "На рабочем столе", "", "", false),
                    toggle(
                        22,
                        "The slam command in a terminal",
                        "Команда slam в терминале",
                        "A link in ~/.local/bin",
                        "Ссылка в ~/.local/bin",
                        false,
                    ),
                    toggle(
                        23,
                        "The powerful graphics card",
                        "Мощная видеокарта",
                        "Two cards found: the game will start on NVIDIA",
                        "Нашли две видеокарты: игра запустится на NVIDIA",
                        true,
                    ),
                ]
            };
            page.blocks = vec![
                caption("Installation folder", "Папка установки"),
                path(folder, PathState::Usual),
                fits("Needs 60 MB, 234 GB free", "Нужно 60 МБ, свободно 234 ГБ"),
                Block::Settings(vec![(String::new(), switches)]),
            ];
            page.next = t("Install", "Установить").into();
        }
        3 => {
            page.step = 3;
            page.closable = false;
            page.title = t("Installing", "Устанавливаем").into();
            page.lead = t(
                "It usually takes a few seconds.",
                "Обычно это несколько секунд.",
            )
            .into();
            page.blocks = vec![Block::Progress(Progress {
                title: t("Copying files", "Копируем файлы").into(),
                done: 0.64,
                percent: "64%".into(),
                stages: vec![
                    (Stage::Done, t("The folder is ready", "Папка готова").into()),
                    (Stage::Running, t("Game files", "Файлы игры").into()),
                    (Stage::Waiting, t("Shortcuts", "Ярлыки").into()),
                    (Stage::Waiting, t("Check", "Проверка").into()),
                ],
            })];
            page.back.clear();
            page.next.clear();
            page.back = t("Cancel", "Отменить").into();
        }
        4 => {
            page.step = 4;
            page.title = t("SLAM is installed", "SLAM установлен").into();
            page.lead = t(
                "Your language and consent are already passed to the game.",
                "Язык и согласие с документами уже переданы в игру.",
            )
            .into();
            page.blocks = vec![Block::Finale {
                title: t("All done", "Всё готово").into(),
                lines: vec![
                    PATH.into(),
                    t(
                        "A shortcut is in the applications menu",
                        "Ярлык — в меню приложений",
                    )
                    .into(),
                ],
            }];
            page.back = t("I will open it later", "Открою потом").into();
            page.next = t("Open SLAM", "Открыть SLAM").into();
        }
        5 => {
            page.steps = texts(&[what, done]);
            page.title = t("SLAM is already installed", "SLAM уже установлен").into();
            page.lead = t(
                "~/.local/share/slam/app · version 0.1.5-alpha",
                "~/.local/share/slam/app · версия 0.1.5-alpha",
            )
            .into();
            let mut update = option(
                30,
                Mark::Icon(Icon::ChevronUp),
                t("Update to 0.2.0-alpha", "Обновить до 0.2.0-alpha"),
                t(
                    "Replace the game, everything else stays",
                    "Заменить игру, всё остальное как было",
                ),
                true,
            );
            update.badge = Badge::New(t("new version", "новая версия").into());
            page.blocks = vec![Block::Options(vec![
                update,
                option(
                    31,
                    Mark::Icon(Icon::Reset),
                    t("Reinstall", "Переустановить"),
                    t(
                        "Put the files and shortcuts anew if something broke",
                        "Поставить файлы и ярлыки заново, если что-то сломалось",
                    ),
                    false,
                ),
                option(
                    32,
                    Mark::Icon(Icon::ChevronRight),
                    t("Move", "Перенести"),
                    t(
                        "To another folder or drive, shortcuts are fixed",
                        "В другую папку или на другой диск, ярлыки исправятся",
                    ),
                    false,
                ),
                option(
                    33,
                    Mark::Icon(Icon::Trash),
                    t("Remove", "Удалить"),
                    t(
                        "Scores and skins stay unless you decide otherwise",
                        "Рекорды и скины останутся, если не решите иначе",
                    ),
                    false,
                ),
            ])];
            page.back.clear();
            page.skip = t("Install another copy", "Установить ещё одну копию").into();
            page.next = t("Update", "Обновить").into();
        }
        6 => {
            page.step = 1;
            page.steps = texts(&[what, t("New folder", "Новая папка"), t("Moving", "Перенос")]);
            page.title = t("Where to move", "Куда перенести").into();
            page.lead = t(
                "First we copy and check, the old copy is removed at the very end.",
                "Сначала копируем и проверяем, старую копию удаляем в самом конце.",
            )
            .into();
            page.blocks = vec![
                caption("Now", "Сейчас"),
                path(PATH, PathState::Shown),
                caption("New folder", "Новая папка"),
                path("/mnt/games/SLAM", PathState::Usual),
                fits("Needs 60 MB, 1.2 TB free", "Нужно 60 МБ, свободно 1,2 ТБ"),
            ];
            page.next = t("Move", "Перенести").into();
        }
        7 => {
            page.step = 1;
            page.steps = texts(&[what, t("Removal", "Удаление")]);
            page.title = t("Remove SLAM?", "Удалить SLAM?").into();
            page.lead = t(
                "The game files, shortcuts and osu! file associations will go.",
                "Уйдут файлы игры, ярлыки и привязка файлов osu!.",
            )
            .into();
            page.blocks = vec![
                caption("Your data", "Ваши данные"),
                Block::Options(vec![
                    option(
                        40,
                        Mark::Icon(Icon::Check),
                        t("Keep", "Оставить"),
                        t(
                            "Install SLAM again and everything is there",
                            "Поставите SLAM снова, и всё будет на месте",
                        ),
                        true,
                    ),
                    option(
                        41,
                        Mark::Icon(Icon::Trash),
                        t("Remove it too", "Удалить и их"),
                        t(
                            "Scores, replays, skins and settings: 1,284 files, 2.1 GB. There is no way back",
                            "Рекорды, реплеи, скины и настройки: 1 284 файла, 2,1 ГБ. Вернуть не получится",
                        ),
                        false,
                    ),
                ]),
                Block::Note(
                    t(
                        "The osu! and lazer folders are not touched. Other files in the game folder stay too.",
                        "Папки osu! и lazer не трогаем. Чужие файлы в папке игры тоже останутся.",
                    )
                    .into(),
                ),
            ];
            page.action = Action::Hold;
            page.next = t("Hold to remove", "Удерживайте, чтобы удалить").into();
        }
        8 => {
            page.steps = texts(&[what, done]);
            page.title = t("SLAM is open now", "SLAM сейчас открыт").into();
            page.lead = t(
                "Close the game and we will go on by ourselves.",
                "Закройте игру, и продолжим сами.",
            )
            .into();
            page.blocks = vec![Block::Message {
                tone: Tone::Warning,
                title: t("Waiting for the game to close", "Ждём, пока игра закроется").into(),
                note: t(
                    "We do not close it ourselves: you may be in the middle of a map.",
                    "Сами её не закрываем: вдруг вы на середине карты.",
                )
                .into(),
            }];
            page.back = t("Cancel", "Отменить").into();
            page.next.clear();
        }
        _ => {
            page.step = 2;
            page.title = folder_title.into();
            page.lead = folder_lead.into();
            page.blocks = vec![
                caption("Installation folder", "Папка установки"),
                path(r"C:\Program Files\SLAM", PathState::Error),
                Block::Message {
                    tone: Tone::Error,
                    title: t(
                        "Not allowed here without administrator rights",
                        "Сюда нельзя без прав администратора",
                    )
                    .into(),
                    note: t(
                        "With them every update would need confirming. Choose another folder or go back to the usual one.",
                        "С ними пришлось бы подтверждать каждое обновление. Выберите другую папку или вернитесь к обычной.",
                    )
                    .into(),
                },
                Block::Button(
                    2,
                    t(
                        r"Back to C:\Users\player\AppData\Local\Programs\SLAM",
                        r"Вернуть C:\Users\player\AppData\Local\Programs\SLAM",
                    )
                    .into(),
                ),
            ];
            page.action = Action::Disabled;
        }
    }
    page
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use slam_text::FontRegistry;
    use slam_ui::theme::Theme;
    use slam_ui::welcome::WelcomeContent;

    use super::*;
    use crate::legal;

    /// Where the footer's buttons begin, less the room over them.
    const BOTTOM: f32 = 508.0;

    fn bottom(page: &Page) -> f32 {
        let fonts = Arc::new(FontRegistry::with_builtin());
        WelcomeContent::new(page, fonts, &Theme::default(), 920.0, 580.0).text_bottom()
    }

    #[test]
    fn every_state_fits_the_installers_window_in_both_languages() {
        for language in ["en", "ru"] {
            for (index, name) in NAMES.iter().enumerate() {
                let bottom = bottom(&page(index, language));
                assert!(bottom <= BOTTOM, "{language} {name}: {bottom}");
            }
        }
    }

    #[test]
    fn every_section_of_the_real_documents_fits_the_installers_window() {
        for language in ["en", "ru"] {
            for (tab, document) in legal::Document::ALL.into_iter().enumerate() {
                let sections = legal::sections(document.text(language));
                for (at, part) in sections.iter().enumerate() {
                    let mut page = page(1, language);
                    if let Block::Document {
                        tab: shown,
                        sections: names,
                        section,
                        text,
                        ..
                    } = &mut page.blocks[0]
                    {
                        *shown = tab;
                        *names = sections.iter().map(|s| s.heading.to_owned()).collect();
                        *section = at;
                        *text = part
                            .text
                            .iter()
                            .map(|p| (p.item, p.text.replace("**", "")))
                            .collect();
                    }
                    let bottom = bottom(&page);
                    assert!(bottom <= BOTTOM, "{language} {tab}/{at}: {bottom}");
                }
            }
        }
    }
}
