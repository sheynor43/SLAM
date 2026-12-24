//! The step that brings beatmaps and settings from the installed games.

use super::*;

impl ShellState {
    pub(super) fn import_blocks(&self, words: &Words) -> Vec<Block> {
        let side = &self.welcome;
        let source = |id, source: Source, mark: &str, name: &str| {
            let games = side.games.as_ref();
            let folder = games.and_then(|games| {
                games.of(source)?;
                match source {
                    Source::Stable => games.found.stable.as_deref(),
                    Source::Lazer => games.found.lazer.as_deref(),
                }
            });
            let badge = if side.imported == Some(source) {
                Badge::Good(words.of("welcome-import-done"))
            } else if folder.is_some() {
                Badge::Good(words.of("welcome-import-found"))
            } else if games.is_some() {
                Badge::Quiet(words.of("welcome-import-missing"))
            } else {
                Badge::None
            };
            Choice {
                id,
                mark: Mark::Text(mark.into()),
                title: words.of(&format!("welcome-import-{name}")),
                note: folder.map_or_else(
                    || words.of("welcome-import-missing-note"),
                    |folder| folder.display().to_string(),
                ),
                badge,
                selected: side.source == Some(source),
                enabled: folder.is_some(),
            }
        };
        let nothing = Choice {
            id: NOTHING,
            mark: Mark::Text("—".into()),
            title: words.of("welcome-import-nothing"),
            note: words.of("welcome-import-nothing-note"),
            badge: Badge::None,
            selected: side.source.is_none(),
            enabled: true,
        };
        let library = Choice {
            id: SOON,
            mark: Mark::Icon(Icon::Library),
            title: words.of("welcome-import-library"),
            note: words.of("welcome-import-library-note"),
            badge: Badge::Quiet(words.of("welcome-soon")),
            ..Choice::default()
        };
        vec![
            Block::Import(
                vec![
                    source(STABLE, Source::Stable, "S", "stable"),
                    source(LAZER, Source::Lazer, "L", "lazer"),
                    nothing,
                ],
                words.of("welcome-import-changes"),
                self.import_facts(words),
            ),
            Block::Choices(vec![library]),
        ]
    }

    /// What the game chosen brings: what it has, and what stays SLAM's own and why.
    fn import_facts(&self, words: &Words) -> Vec<Fact> {
        let side = &self.welcome;
        let import = side
            .source
            .and_then(|source| side.games.as_ref()?.of(source).cloned());
        let Some(mut import) = import else {
            return vec![Fact {
                changes: false,
                name: words.of("welcome-import-no-changes"),
                value: String::new(),
            }];
        };
        self.keep_known_skin(&mut import);
        let mut facts: Vec<Fact> = Item::ALL
            .into_iter()
            .filter_map(|item| {
                let name = words.of(item_key(item));
                if import.has(item) {
                    let default = item == Item::Skin && import.skin == Some(None);
                    let value = if default {
                        words.of("settings-option-default-skin")
                    } else if let Some(on) = switch_of(item, &import) {
                        words.of(if on {
                            "toolbar-value-on"
                        } else {
                            "toolbar-value-off"
                        })
                    } else {
                        import.text(item).unwrap_or_default()
                    };
                    return Some(Fact {
                        changes: true,
                        name,
                        value,
                    });
                }
                // Lazer keeps these in its database.
                (side.source == Some(Source::Lazer) && matches!(item, Item::Keys | Item::Skin))
                    .then(|| Fact {
                        changes: false,
                        name,
                        value: words.of("welcome-import-unread"),
                    })
            })
            .collect();
        facts.push(Fact {
            changes: false,
            name: words.of("welcome-item-offset"),
            value: words.of("welcome-item-offset-note"),
        });
        facts
    }
}

/// What `import` puts a switch to; `None` for what is not one, or is several.
pub(super) fn switch_of(item: Item, import: &Import) -> Option<bool> {
    match item {
        Item::MouseButtons => import.mouse_buttons,
        Item::BeatmapSkins => import.beatmap_skins,
        Item::Snaking => import.snaking_in,
        Item::HitLighting => import.hit_lighting,
        Item::KeyOverlay => import.key_overlay,
        _ => None,
    }
}

pub(super) fn item_key(item: Item) -> &'static str {
    match item {
        Item::Volume => "welcome-volume",
        Item::Keys => "welcome-keys",
        Item::MouseButtons => "welcome-mouse",
        Item::Sensitivity => "welcome-item-sensitivity",
        Item::Dim => "welcome-item-dim",
        Item::CursorSize => "welcome-item-cursor",
        Item::Skin => "welcome-skin",
        Item::BeatmapSkins => "welcome-item-beatmap-skins",
        Item::Snaking => "welcome-item-snaking",
        Item::HitLighting => "welcome-item-lighting",
        Item::KeyOverlay => "welcome-item-key-overlay",
    }
}

/// `n` with a thin gap between the thousands.
pub(super) fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut text = String::with_capacity(digits.len() + digits.len() / 3 * 2);
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push('\u{a0}');
        }
        text.push(digit);
    }
    text
}
