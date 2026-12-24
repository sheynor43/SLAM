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

    /// Its text in `language`, English for one it is not written in.
    pub fn text(self, language: &str) -> &'static str {
        match (self, is_russian(language)) {
            (Document::Privacy, false) => include_str!("../../../docs/legal/en/privacy.md"),
            (Document::Privacy, true) => include_str!("../../../docs/legal/ru/privacy.md"),
            (Document::Agreement, false) => include_str!("../../../docs/legal/en/agreement.md"),
            (Document::Agreement, true) => include_str!("../../../docs/legal/ru/agreement.md"),
        }
    }

    /// Its page in the project's repository.
    pub fn url(self, russian: bool) -> String {
        let (language, file) = (
            if russian { "ru" } else { "en" },
            match self {
                Document::Privacy => "privacy",
                Document::Agreement => "agreement",
            },
        );
        let repository = crate::feedback::REPO_URL;
        format!("{repository}/blob/main/docs/legal/{language}/{file}.md")
    }
}

pub fn is_russian(language: &str) -> bool {
    language.starts_with("ru")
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
    fn both_languages_have_the_same_sections_and_this_version() {
        for document in Document::ALL {
            let [en, ru] = ["en", "ru"].map(|language| document.text(language));
            assert!(en.contains(&format!("Version {VERSION},")), "{document:?}");
            assert!(ru.contains(&format!("Версия {VERSION},")), "{document:?}");
            let shape = |text| -> Vec<Vec<bool>> {
                let sections: Vec<Section<'_>> = sections(text);
                let items = |s: &Section<'_>| s.text.iter().map(|p| p.item).collect();
                sections.iter().map(items).collect()
            };
            assert_eq!(shape(en), shape(ru), "{document:?}");
            assert!(shape(en).len() > 4 && shape(en).iter().all(|s| !s.is_empty()));
        }
    }

    #[test]
    fn a_document_leads_to_its_page() {
        assert_eq!(
            Document::Privacy.url(false),
            "https://github.com/sheynor43/SLAM/blob/main/docs/legal/en/privacy.md"
        );
        assert!(Document::Agreement.url(true).ends_with("/ru/agreement.md"));
    }
}
