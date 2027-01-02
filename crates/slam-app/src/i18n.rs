//! Language choices shared by the game and installer, and the `i18n check` command.

use slam_text::Icon;
use slam_ui::i18n::{BUILTIN_LANGUAGES, FALLBACK_LANGUAGE, Localizer, check};
use slam_ui::welcome::{Choice, Flag, Id, Mark};

/// The settings list, welcome window and installer all use the same order and native names.
pub(crate) fn language_choices(localizer: &Localizer, selected: &str, first: Id) -> Vec<Choice> {
    BUILTIN_LANGUAGES
        .iter()
        .enumerate()
        .map(|(i, language)| {
            let tag = language.langid;
            Choice {
                id: first + i as Id,
                mark: match tag {
                    "en" => Mark::Flag(Flag::Gb),
                    "ru" => Mark::Flag(Flag::Ru),
                    "zh-CN" => Mark::Flag(Flag::Cn),
                    _ => Mark::Icon(Icon::Globe),
                },
                title: localizer
                    .language_name(tag)
                    .map_or_else(|| tag.to_owned(), |name| name.into_owned()),
                selected: tag == selected,
                enabled: true,
                ..Choice::default()
            }
        })
        .collect()
}

#[cfg(windows)]
pub(crate) fn system_language() -> &'static str {
    // SAFETY: no arguments. Reads the Windows UI language, independent of the shell's LANG.
    let id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
    windows_language(id)
}

#[cfg(any(windows, test))]
fn windows_language(id: u16) -> &'static str {
    match id {
        // zh-Hans, zh-CN, zh-SG. The primary language alone also matches Traditional Chinese.
        0x0004 | 0x0804 | 0x1004 => "zh-CN",
        _ if id & 0x3ff == 0x19 => "ru",
        _ => FALLBACK_LANGUAGE,
    }
}

#[cfg(not(windows))]
pub(crate) fn system_language() -> &'static str {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
        .map_or(FALLBACK_LANGUAGE, |value| locale_language(&value))
}

#[cfg(any(not(windows), test))]
fn locale_language(locale: &str) -> &'static str {
    let name = locale
        .split(['.', '@'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let mut parts = name.split(['-', '_']);
    match (parts.next(), parts.next()) {
        (Some("zh"), Some("hans" | "cn" | "sg")) => "zh-CN",
        (Some("ru"), _) => "ru",
        _ => FALLBACK_LANGUAGE,
    }
}

pub const USAGE: &str = "usage: slam i18n check";

/// Runs the subcommand; `Ok(true)` means the locales are clean.
pub fn run(mut args: impl Iterator<Item = String>) -> Result<bool, String> {
    match args.next().as_deref() {
        Some("check") if args.next().is_none() => {
            let report =
                check(&BUILTIN_LANGUAGES[0], &BUILTIN_LANGUAGES[1..]).map_err(|e| e.to_string())?;
            print!("{report}");
            Ok(report.is_clean())
        }
        _ => Err("expected `check`".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_ui_languages_distinguish_chinese_scripts() {
        for id in [0x0004, 0x0804, 0x1004] {
            assert_eq!(windows_language(id), "zh-CN");
        }
        for id in [0x0419, 0x0819] {
            assert_eq!(windows_language(id), "ru");
        }
        for id in [0x0404, 0x0c04, 0x1404, 0x7c04, 0x0409, 0x0422] {
            assert_eq!(windows_language(id), "en");
        }
    }

    #[test]
    fn locales_handle_encodings_regions_and_scripts() {
        for locale in ["zh_CN.UTF-8", "zh_SG", "zh-Hans", "ZH_hans_CN.utf8"] {
            assert_eq!(locale_language(locale), "zh-CN");
        }
        for locale in ["zh_Hant_CN", "zh_TW", "zh_HK", "C.UTF-8", "en_GB", "rust"] {
            assert_eq!(locale_language(locale), "en");
        }
        assert_eq!(locale_language("ru_RU.UTF-8"), "ru");
    }

    #[test]
    fn choices_use_native_names_and_flags_without_subtitles() {
        let localizer = Localizer::builtin().unwrap();
        for source in BUILTIN_LANGUAGES {
            localizer.set_language(source.langid).unwrap();
            let items = language_choices(&localizer, source.langid, 100);
            assert_eq!(items.iter().filter(|item| item.selected).count(), 1);
            for (tag, name, flag) in [
                ("en", "English", Flag::Gb),
                ("ru", "Русский", Flag::Ru),
                ("zh-CN", "简体中文", Flag::Cn),
            ] {
                let item = items.iter().find(|item| item.title == name).unwrap();
                assert_eq!(item.mark, Mark::Flag(flag));
                assert_eq!(item.selected, source.langid == tag);
                assert!(item.note.is_empty() && item.enabled);
                assert_eq!(BUILTIN_LANGUAGES[usize::from(item.id - 100)].langid, tag);
            }
        }
    }
}
