//! The privacy policy and the user agreement (ADR-0281): the same files the project's page
//! shows, in the binary, so that the welcome window can show them without the network.

/// The version of the texts. Raised with a change that matters to the player: the window then
/// shows them again.
pub const VERSION: u32 = 1;

/// The documents, in the order they are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Document {
    Privacy,
    Agreement,
}

impl Document {
    pub const ALL: [Document; 2] = [Document::Privacy, Document::Agreement];

    /// Its offline text, with English as the fallback.
    pub fn text(self, language: &str) -> &'static str {
        match (self, Language::from_tag(language)) {
            (Self::Privacy, Language::English) => include_str!("../../../docs/legal/en/privacy.md"),
            (Self::Privacy, Language::Russian) => include_str!("../../../docs/legal/ru/privacy.md"),
            (Self::Privacy, Language::SimplifiedChinese) => {
                include_str!("../../../docs/legal/zh-CN/privacy.md")
            }
            (Self::Agreement, Language::English) => {
                include_str!("../../../docs/legal/en/agreement.md")
            }
            (Self::Agreement, Language::Russian) => {
                include_str!("../../../docs/legal/ru/agreement.md")
            }
            (Self::Agreement, Language::SimplifiedChinese) => {
                include_str!("../../../docs/legal/zh-CN/agreement.md")
            }
        }
    }

    /// Only link to translations already published on main. The Chinese button
    /// explicitly offers the English original until the translation is published.
    pub fn url(self, language: Language) -> String {
        let language = match language {
            Language::English | Language::SimplifiedChinese => "en",
            Language::Russian => "ru",
        };
        let file = match self {
            Self::Privacy => "privacy",
            Self::Agreement => "agreement",
        };
        let repository = crate::feedback::REPO_URL;
        format!("{repository}/blob/main/docs/legal/{language}/{file}.md")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    English,
    Russian,
    SimplifiedChinese,
}

impl Language {
    pub fn from_tag(tag: &str) -> Self {
        if tag == "ru" || tag.starts_with("ru-") {
            Self::Russian
        } else if tag.eq_ignore_ascii_case("zh-CN") {
            Self::SimplifiedChinese
        } else {
            Self::English
        }
    }
}

/// The installer and the game display the same offline document. Only the game
/// offers a link to the published copy.
pub(crate) fn block(
    localizer: &slam_ui::i18n::Localizer,
    tab: usize,
    section: usize,
    open: Option<slam_ui::welcome::Id>,
) -> slam_ui::welcome::Block {
    let words = |key| localizer.format(key, None).into_owned();
    let document = Document::ALL[tab];
    let sections = sections(document.text(&localizer.language().to_string()));
    let section = section.min(sections.len().saturating_sub(1));
    let text = sections.get(section).map_or(Vec::new(), |section| {
        section
            .text
            .iter()
            .map(|p| (p.item, p.text.replace("**", "")))
            .collect()
    });
    slam_ui::welcome::Block::Document {
        tabs: vec![
            words("welcome-document-privacy"),
            words("welcome-document-agreement"),
        ],
        tab,
        sections: sections.iter().map(|s| s.heading.to_owned()).collect(),
        section,
        text,
        open: open
            .map(|id| (id, words("welcome-document-open")))
            .unwrap_or_default(),
    }
}

/// A paragraph, or an item of a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Paragraph<'a> {
    pub item: bool,
    pub text: &'a str,
}

/// A part of a document under its own heading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section<'a> {
    pub heading: &'a str,
    pub text: Vec<Paragraph<'a>>,
}

/// The sections of `text`: what is under each `## ` heading, a paragraph or an item a line.
/// The title and the version above the first heading are left out.
pub fn sections(text: &str) -> Vec<Section<'_>> {
    let mut sections: Vec<Section<'_>> = Vec::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if let Some(heading) = line.strip_prefix("## ") {
            sections.push(Section {
                heading,
                text: Vec::new(),
            });
        } else if let Some(section) = sections.last_mut() {
            let item = line.strip_prefix("- ");
            section.text.push(Paragraph {
                item: item.is_some(),
                text: item.unwrap_or(line),
            });
        }
    }
    sections
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translations_keep_the_version_date_paragraphs_and_lists() {
        for document in Document::ALL {
            let shape = |text| -> Vec<Vec<bool>> {
                sections(text)
                    .iter()
                    .map(|s| s.text.iter().map(|p| p.item).collect())
                    .collect()
            };
            let expected = shape(document.text("en"));
            assert!(expected.len() > 4 && expected.iter().all(|s| !s.is_empty()));
            for (tag, version) in [
                ("en", format!("Version {VERSION}, 25 December 2026.")),
                ("ru", format!("Версия {VERSION}, 25 декабря 2026 года.")),
                ("zh-CN", format!("第 {VERSION} 版，2026 年 12 月 25 日。")),
            ] {
                let text = document.text(tag);
                assert_eq!(
                    text.lines().nth(2),
                    Some(version.as_str()),
                    "{tag} {document:?}"
                );
                assert_eq!(shape(text), expected, "{tag} {document:?}");
                assert_eq!(
                    text.contains("https://github.com/sheynor43/SLAM/issues"),
                    document == Document::Privacy
                );
            }
        }
    }

    #[test]
    fn unsupported_languages_fall_back_to_english() {
        for doc in Document::ALL {
            assert_eq!(doc.text("ru-RU"), doc.text("ru"));
            assert_eq!(doc.text("zh-cn"), doc.text("zh-CN"));
            for tag in ["fr", "zh-TW", "zh-Hant", ""] {
                assert_eq!(doc.text(tag), doc.text("en"));
            }
        }
    }

    #[test]
    fn links_point_to_published_documents() {
        for (doc, file) in [
            (Document::Privacy, "privacy"),
            (Document::Agreement, "agreement"),
        ] {
            for (language, published) in [
                (Language::English, "en"),
                (Language::Russian, "ru"),
                (Language::SimplifiedChinese, "en"),
            ] {
                assert_eq!(
                    doc.url(language),
                    format!(
                        "https://github.com/sheynor43/SLAM/blob/main/docs/legal/{published}/{file}.md"
                    )
                );
            }
        }
    }
}
