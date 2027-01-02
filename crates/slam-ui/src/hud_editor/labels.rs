//! The editor's texts, localised once.

use std::collections::HashMap;

use super::catalogue::{CATALOGUE, Group, Sample};
use crate::i18n::{FluentArgs, Localizer};

/// Where an element's name goes in a text.
pub(crate) const NAME_SLOT: char = '\u{1}';

/// Counts of selected elements with their own plural form.
const COUNTS: usize = 65;

/// Every key the screen shows besides the components' names.
pub(crate) const KEYS: &[&str] = &[
    "hud-editor-file",
    "hud-editor-edit",
    "hud-editor-view",
    "hud-editor-unsaved",
    "hud-editor-preview-skin",
    "hud-editor-save",
    "hud-editor-save-failed",
    "hud-editor-not-drawn",
    "hud-editor-action-failed",
    "hud-editor-name-taken",
    "hud-editor-components",
    "hud-default-text",
    "hud-editor-layers",
    "hud-editor-search",
    "hud-editor-layers-top",
    "hud-editor-layers-hint",
    "hud-editor-nothing-found",
    "hud-editor-component-unknown",
    "hud-editor-component-spectators",
    "hud-editor-component-team-flag",
    "hud-editor-component-stable-replay",
    "hud-editor-component-stable-online",
    "hud-editor-undrawn-plate",
    "hud-editor-snap",
    "hud-editor-aspect-window",
    "hud-editor-empty-plate",
    "hud-editor-key-arrows",
    "hud-editor-key-shift",
    "hud-editor-key-clone",
    "hud-editor-key-undo",
    "hud-editor-key-delete",
    "hud-editor-key-panels",
    "hud-editor-hint-move",
    "hud-editor-hint-shift",
    "hud-editor-hint-clone",
    "hud-editor-hint-undo",
    "hud-editor-hint-delete",
    "hud-editor-hint-panels",
    "hud-editor-nothing-selected",
    "hud-editor-align",
    "hud-editor-place",
    "hud-editor-closest-edge",
    "hud-editor-closest-edge-hint",
    "hud-editor-anchor",
    "hud-editor-origin",
    "hud-editor-look",
    "hud-editor-size",
    "hud-editor-rotation",
    "hud-editor-opacity",
    "hud-editor-settings",
    "hud-editor-sprites",
    "hud-editor-sprites-skin",
    "hud-editor-sprites-layout",
    "hud-editor-folder",
    "hud-editor-clone",
    "hud-editor-delete",
    "hud-editor-menu-save",
    "hud-editor-menu-save-new",
    "hud-editor-menu-export",
    "hud-editor-menu-revert",
    "hud-editor-menu-exit",
    "hud-editor-menu-undo",
    "hud-editor-menu-redo",
    "hud-editor-menu-cut",
    "hud-editor-menu-copy",
    "hud-editor-menu-paste",
    "hud-editor-menu-select-all",
    "hud-editor-menu-hide-panels",
    "hud-editor-menu-snap",
    "hud-editor-menu-anchor",
    "hud-editor-menu-origin",
    "hud-editor-menu-closest",
    "hud-editor-menu-reset-place",
    "hud-editor-menu-reset-rotation",
    "hud-editor-menu-reset-size",
    "hud-editor-menu-front",
    "hud-editor-menu-back",
    "hud-editor-anchor-top-left",
    "hud-editor-anchor-top-centre",
    "hud-editor-anchor-top-right",
    "hud-editor-anchor-centre-left",
    "hud-editor-anchor-centre",
    "hud-editor-anchor-centre-right",
    "hud-editor-anchor-bottom-left",
    "hud-editor-anchor-bottom-centre",
    "hud-editor-anchor-bottom-right",
    "hud-editor-save-title",
    "hud-editor-save-skin",
    "hud-editor-save-skin-warning",
    "hud-editor-save-layout",
    "hud-editor-save-layout-hint",
    "hud-editor-save-new-skin",
    "hud-editor-save-new-skin-hint",
    "hud-editor-cancel",
    "hud-editor-leave-title",
    "hud-editor-leave-text",
    "hud-editor-leave-discard",
    "hud-editor-leave-stay",
    "hud-editor-revert-title",
    "hud-editor-revert-text",
    "hud-editor-revert-confirm",
    "hud-editor-font-default",
    "hud-editor-typeface-torus-alternate",
    "hud-editor-weight-light",
    "hud-editor-weight-regular",
    "hud-editor-weight-medium",
    "hud-editor-weight-semibold",
    "hud-editor-weight-bold",
    "hud-editor-weight-black",
    "hud-editor-attribute-circle-size",
    "hud-editor-attribute-drain",
    "hud-editor-attribute-accuracy",
    "hud-editor-attribute-approach",
    "hud-editor-attribute-stars",
    "hud-editor-attribute-title",
    "hud-editor-attribute-artist",
    "hud-editor-attribute-difficulty",
    "hud-editor-attribute-creator",
    "hud-editor-attribute-length",
    "hud-editor-attribute-status",
    "hud-editor-attribute-bpm",
    "hud-editor-attribute-source",
    "hud-editor-attribute-max-pp",
    "hud-editor-mode-simple",
    "hud-editor-mode-normal",
    "hud-editor-mode-all",
    "hud-editor-flow-horizontal",
    "hud-editor-flow-vertical",
    "hud-editor-meter-legacy",
    "hud-editor-meter-bar",
    "hud-editor-marker-none",
    "hud-editor-marker-circle",
    "hud-editor-marker-line",
    "hud-editor-digits-own",
    "hud-editor-digits-score",
    "hud-editor-digits-combo",
    "hud-editor-digits-circle",
    "hud-editor-setting-digits",
    "hud-editor-setting-unit-colour",
    "hud-editor-setting-glow-colour",
    "hud-editor-setting-outline-width",
    "hud-editor-setting-outline-colour",
    "hud-editor-colour-own",
    "hud-editor-hue",
    "hud-editor-saturation",
    "hud-editor-brightness",
    "hud-editor-setting-first-colour",
    "hud-editor-setting-own-colour",
    "hud-editor-setting-others-colour",
    "hud-editor-setting-plate-colour",
    "hud-editor-cross-x",
    "hud-editor-setting-collapse",
    "hud-editor-meter-colour",
    "hud-editor-shape-circle",
    "hud-editor-shape-square",
    "hud-editor-setting-count",
    "hud-editor-setting-spacing",
    "hud-editor-setting-shape",
    "hud-editor-setting-wireframe",
    "hud-editor-setting-label",
    "hud-editor-setting-relative",
    "hud-editor-setting-bend",
    "hud-editor-expand-hover",
    "hud-editor-expand-always",
    "hud-editor-expand-never",
    "hud-editor-setting-extended",
    "hud-editor-setting-expansion",
    "hud-editor-setting-invert",
    "hud-editor-setting-spin",
    "hud-editor-image-none",
    "hud-editor-image-pick",
    "hud-editor-image-hint",
    "hud-editor-cross-plus",
    "hud-editor-place-absolute",
    "hud-editor-place-normalised",
    "hud-editor-setting-place",
    "hud-editor-setting-hit-size",
    "hud-editor-setting-hit-style",
    "hud-editor-setting-average-size",
    "hud-editor-setting-average-style",
    "hud-editor-setting-font",
    "hud-editor-setting-typeface",
    "hud-editor-setting-weight",
    "hud-editor-setting-text-colour",
    "hud-editor-setting-colour",
    "hud-editor-setting-text",
    "hud-editor-setting-attribute",
    "hud-editor-setting-template",
    "hud-editor-setting-mode",
    "hud-editor-setting-flow",
    "hud-editor-setting-names",
    "hud-editor-setting-max",
    "hud-editor-setting-style",
    "hud-editor-setting-line-thickness",
    "hud-editor-setting-colour-bar",
    "hud-editor-setting-average",
    "hud-editor-setting-marker",
    "hud-editor-setting-time",
    "hud-editor-setting-corner",
    "hud-editor-setting-card",
    "hud-editor-setting-width",
    "hud-editor-setting-height",
    "hud-editor-setting-brightness",
    "hud-editor-setting-contrast",
    "hud-editor-setting-saturation",
    "hud-editor-setting-hue",
    "hud-editor-setting-tint",
];

/// The texts of the screen; build them again when the language changes.
#[derive(Clone, Debug, Default)]
pub struct EditorLabels {
    texts: HashMap<&'static str, String>,
    /// "N elements", by N.
    counts: Vec<String>,
}

impl EditorLabels {
    /// Resolves every key of the screen. Allocates: not for the hot path.
    pub fn from_localizer(loc: &Localizer) -> EditorLabels {
        let components = CATALOGUE.iter().flat_map(|c| [c.name_key, c.detail_key]);
        let samples = CATALOGUE.iter().filter_map(|c| match c.sample {
            Sample::Label(key) => Some(key),
            _ => None,
        });
        let texts = KEYS
            .iter()
            .copied()
            .chain(components)
            .chain(samples)
            .chain(Group::EVERY.map(Group::key))
            .map(|key| {
                // The plate's name is filled in as the screen is laid out.
                let mut args = FluentArgs::new();
                args.set("name", NAME_SLOT.to_string());
                let args = matches!(key, "hud-editor-empty-plate" | "hud-editor-undrawn-plate")
                    .then_some(&args);
                (key, loc.format(key, args).into_owned())
            })
            .collect();
        let counts = (0..COUNTS)
            .map(|n| {
                let mut args = FluentArgs::new();
                args.set("count", n);
                loc.format("hud-editor-count", Some(&args)).into_owned()
            })
            .collect();
        EditorLabels { texts, counts }
    }

    pub(crate) fn t<'a>(&'a self, key: &'static str) -> &'a str {
        self.texts.get(key).map_or(key, String::as_str)
    }

    pub(crate) fn count(&self, n: usize) -> &str {
        self.counts
            .get(n)
            .or_else(|| self.counts.get(COUNTS - 1))
            .map_or("", String::as_str)
    }
}
