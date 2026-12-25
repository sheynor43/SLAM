//! Draw side of the mod select panel in the slam style (ADR-0242, `docs/design/mockups/
//! mods.png`): the title row with the search and the effect chips, the presets column, the
//! mod columns with their tiles and the settings under a tile, the bottom row.
//!
//! Texts are laid out when the window, the scale or the language change, and the ones that
//! follow the state (the query, the effect, the reasons, the presets, the settings' values)
//! again only when what they show changes, so a steady frame allocates nothing.

use std::cell::Cell;
use std::fmt::Write as _;
use std::sync::Arc;

use slam_render::Color;
use slam_render::sprite::Affine;

use super::mod_anim::{Accordion, Button, CHIP_COUNT, ChipShapes, EffectRoll, ModPanelAnim};
use slam_text::FontRegistry;

use super::mod_select::{
    COLUMN_KINDS, Flow, MAX_COLUMN_MODS, MAX_COLUMNS, MAX_PRESETS, MAX_SETTING_ROWS, ModEffect,
    ModHover, ModSelectLayout, ModSelectSnapshot, PRESETS_COLUMN, PresetEntry, SEARCH_ICON,
    SettingRowKind, TileBlockers, TileFlags, TileMeasure, TileMultipliers, column_kind,
    has_hotkey_column, page_of, push_multiplier,
};
use super::{ModColumns, SearchQuery};
use crate::anim::{Towards, ease_in_out_cubic};
use crate::menu::Rect;
use crate::menu::view::{Face, Line, Typesetter};
use crate::settings_screen::icons::Icon;
use crate::theme::{Animations, Theme, faded};
use crate::typing::TypeFeedback;
use crate::widgets::edit_line::EditLineView;
use crate::widgets::{Look, Selection};

/// The panel's own texts, localised (ADR-0242).
#[derive(Clone, Debug, Default)]
pub struct ModPanelLabels {
    /// In the empty search box.
    pub search_placeholder: String,
    /// The presets column's title and its "save current" row.
    pub presets: String,
    pub save_preset: String,
    /// The bottom row: "deselect all" with its key's name, "random mods".
    pub deselect_all: String,
    pub deselect_key: String,
    pub random: String,
    /// Before the acronyms a tile is incompatible with: "Incompatible with".
    pub incompatible: String,
    /// The same before the mods in a tile's second line.
    pub not_with: String,
    /// After the name of a preset's skin that is not in the skins folder.
    pub skin_missing: String,
    /// The save form: its caption, the name field's placeholder, the mods' and the skin's
    /// captions, the two skin choices, what the form shows for the default skin, and its
    /// buttons.
    pub form_title: String,
    pub form_name: String,
    pub form_mods: String,
    pub form_skin: String,
    pub form_keep: String,
    pub form_current: String,
    pub form_default_skin: String,
    pub form_cancel: String,
    pub form_save: String,
    /// The form's caption when it edits a preset.
    pub form_edit_title: String,
    /// A preset's right-click menu: edit (name and skin), remove the skin, give it the
    /// selected mods, delete (held).
    pub menu: [String; 4],
    /// The effect chips' captions: stars, AR / OD, CS / HP, BPM · length, score.
    pub effect: [String; 5],
    /// The key hints: the key groups ("Q…P", "A…L", "Z…M"), what they do, Esc and what it
    /// does.
    pub hint_keys: [String; 3],
    pub hint_toggle: String,
    pub hint_close_key: String,
    pub hint_close: String,
}

/// The faces of the panel's texts at `scale` pixels per mockup unit.
struct Faces {
    title: Face,
    search: Face,
    caption: Face,
    value: Face,
    value_small: Face,
    column: Face,
    acronym: Face,
    name: Face,
    desc: Face,
    multiplier: Face,
    reason: Face,
    hotkey: Face,
    preset: Face,
    chip: Face,
    skin: Face,
    bar: Face,
    key: Face,
    setting: Face,
}

impl Faces {
    fn new(theme: &Theme, scale: f32) -> Faces {
        let m = &theme.mod_mock;
        let face = |size: f32, weight: u16| Face {
            size: size * scale,
            weight,
            width: slam_text::NORMAL_WIDTH,
        };
        let (regular, semibold, bold) = (theme.font_weight, theme.semibold_weight, 700);
        Faces {
            title: face(m.title_font, bold),
            search: face(m.bar_font, regular),
            caption: face(m.effect_caption_font, regular),
            value: face(m.effect_value_font, bold),
            value_small: face(m.effect_value_font * 0.82, semibold),
            column: face(m.column_font, bold),
            acronym: face(m.tile_acronym_font, 800),
            name: face(m.tile_name_font, semibold),
            desc: face(m.tile_desc_font, regular),
            multiplier: face(m.tile_multiplier_font, bold),
            reason: face(m.tile_reason_font, semibold),
            hotkey: face(m.hotkey_font, bold),
            preset: face(m.preset_font, semibold),
            chip: face(m.preset_chip_font, 800),
            skin: face(m.preset_skin_font, regular),
            bar: face(m.bar_font, semibold),
            key: face(m.bar_key_font, semibold),
            setting: face(m.setting_font, regular),
        }
    }
}

/// Measures the panel's texts as [`ModPanelView`] lays them out, for the update thread's
/// layout ([`ModSelectLayout::fit`]). Allocates: call it when the window, the scale or the
/// language change.
pub fn measure_mod_select(
    registry: Arc<FontRegistry>,
    theme: &Theme,
    labels: &super::SongSelectLabels,
    layout: &ModSelectLayout,
) -> TileMeasure {
    let theme = theme.song_select();
    let mut type_setter = Typesetter::new(registry, theme.font_weight);
    let mut view = ModPanelView::new(labels);
    view.lay_out(&mut type_setter, &theme, layout)
}

/// What a value slot of the open settings shows, and its text.
struct ValueSlot {
    shown: Option<(u64, u8)>,
    line: Line,
}

/// One effect chip's texts: the caption, the value before the mods ("2.42 →") and after.
struct EffectChip {
    caption: Line,
    before: Line,
    after: Line,
}

/// The texts of the panel.
pub(super) struct ModPanelView {
    labels: ModPanelLabels,
    mod_columns: ModColumns,
    title: Line,
    search: EditLineView,
    search_type: TypeFeedback,
    search_for: Option<SearchQuery>,
    placeholder: Line,
    effect: [EffectChip; 5],
    effect_for: Option<[u64; 16]>,
    /// Whether each chip shows its value before the mods.
    changed: [bool; CHIP_COUNT],
    roll: EffectRoll,
    chips: ChipShapes,
    accordion: Accordion,
    /// The panel's top as drawn, below its highest place, and its way there.
    lift: Towards,
    lifted: Option<f32>,
    tip: Tip,
    /// By [`column_kind`].
    column_titles: [Line; COLUMN_KINDS],
    presets_title: Line,
    acronyms: Vec<Vec<Line>>,
    names: Vec<Vec<Line>>,
    descs: Vec<Vec<Line>>,
    /// The line under a tile's name: what the mod does in a few words, or what it does not
    /// go with.
    shorts: Vec<Vec<Line>>,
    blocks: Vec<Vec<Line>>,
    multipliers: Vec<Vec<Line>>,
    multipliers_for: Option<TileMultipliers>,
    hotkeys: Vec<Vec<Line>>,
    hotkeys_for: Option<[[u8; MAX_COLUMN_MODS]; MAX_COLUMNS]>,
    reasons: Vec<Vec<Line>>,
    reasons_for: Option<TileBlockers>,
    preset_names: Vec<Line>,
    preset_chips: Vec<Vec<Line>>,
    preset_skins: Vec<Line>,
    presets_for: Option<usize>,
    save: Line,
    /// The save form's static texts, the name typed so far, the skin in use and the chips
    /// of the mods it keeps.
    form: [Line; 9],
    form_name: Line,
    form_name_for: Option<SearchQuery>,
    form_skin_name: Line,
    form_skin_for: Option<usize>,
    form_chips: Vec<Line>,
    form_chips_for: Option<(TileFlags, Option<usize>, usize)>,
    /// The skin of the preset the form edits.
    form_preset_skin: Line,
    form_edit_title: Line,
    menu: [Line; 4],
    anim: ModPanelAnim,
    deselect: Line,
    deselect_key: Line,
    random: Line,
    hint_keys: [Line; 3],
    hint_toggle: Line,
    hint_close_key: Line,
    hint_close: Line,
    setting_lines: Vec<(&'static str, Line)>,
    value_slots: Vec<ValueSlot>,
    faces: Option<Faces>,
}

/// The save form's static texts, by position in `ModPanelView::form`.
const FORM_TITLE: usize = 0;
const FORM_NAME: usize = 1;
const FORM_MODS: usize = 2;
const FORM_SKIN: usize = 3;
const FORM_KEEP: usize = 4;
const FORM_CURRENT: usize = 5;
const FORM_DEFAULT_SKIN: usize = 6;
const FORM_CANCEL: usize = 7;
const FORM_SAVE: usize = 8;

/// Room reserved in every text buffer.
const TEXT_CAPACITY: usize = 64;
/// Most chips a preset row shows.
const PRESET_CHIPS: usize = 8;

fn line(text: &str) -> Line {
    let mut line = Line::new(text);
    line.text.reserve(TEXT_CAPACITY);
    line
}

impl ModPanelView {
    /// Goes on with the motion of the panel this one takes the place of.
    pub(super) fn carry_motion(&mut self, old: &ModPanelView) {
        self.anim = old.anim;
    }

    pub(super) fn new(labels: &super::SongSelectLabels) -> ModPanelView {
        let panel = &labels.mod_panel;
        let per_tile = |f: &dyn Fn(usize, usize) -> Line| -> Vec<Vec<Line>> {
            labels
                .mod_columns
                .iter()
                .enumerate()
                .map(|(c, acronyms)| (0..acronyms.len()).map(|i| f(c, i)).collect())
                .collect()
        };
        let text_of = |c: usize, i: usize, desc: bool| -> String {
            labels.mod_texts[c]
                .get(i)
                .map(|t| if desc { &t.description } else { &t.name }.clone())
                .unwrap_or_else(|| {
                    if desc {
                        String::new()
                    } else {
                        labels.mod_columns[c][i].to_owned()
                    }
                })
        };
        ModPanelView {
            labels: panel.clone(),
            mod_columns: labels.mod_columns,
            title: line(&labels.mods_title),
            search: EditLineView::new(),
            search_type: TypeFeedback::new(),
            search_for: None,
            placeholder: line(&panel.search_placeholder),
            effect: std::array::from_fn(|i| EffectChip {
                caption: line(&panel.effect[i]),
                before: line(""),
                after: line(""),
            }),
            effect_for: None,
            changed: [false; CHIP_COUNT],
            roll: EffectRoll::default(),
            chips: ChipShapes::default(),
            accordion: Accordion::default(),
            lift: Towards::default(),
            lifted: None,
            tip: Tip::default(),
            column_titles: std::array::from_fn(|i| line(&labels.mod_column_titles[i])),
            presets_title: line(&panel.presets),
            acronyms: per_tile(&|c, i| line(labels.mod_columns[c][i])),
            names: per_tile(&|c, i| line(&text_of(c, i, false))),
            descs: per_tile(&|c, i| line(&text_of(c, i, true))),
            shorts: per_tile(&|c, i| line(labels.mod_texts[c].get(i).map_or("", |t| &t.short))),
            blocks: per_tile(&|_, _| line("")),
            multipliers: per_tile(&|_, _| line("")),
            multipliers_for: None,
            hotkeys: per_tile(&|_, _| line("")),
            hotkeys_for: None,
            reasons: per_tile(&|_, _| line("")),
            reasons_for: None,
            preset_names: (0..MAX_PRESETS).map(|_| line("")).collect(),
            preset_chips: (0..MAX_PRESETS)
                .map(|_| (0..PRESET_CHIPS).map(|_| line("")).collect())
                .collect(),
            preset_skins: (0..MAX_PRESETS).map(|_| line("")).collect(),
            presets_for: None,
            save: line(&format!("+ {}", panel.save_preset)),
            form: [
                &panel.form_title,
                &panel.form_name,
                &panel.form_mods,
                &panel.form_skin,
                &panel.form_keep,
                &panel.form_current,
                &panel.form_default_skin,
                &panel.form_cancel,
                &panel.form_save,
            ]
            .map(|text| line(text)),
            form_name: line(""),
            form_name_for: None,
            form_skin_name: line(""),
            form_skin_for: None,
            form_chips: (0..PRESET_CHIPS).map(|_| line("")).collect(),
            form_chips_for: None,
            form_preset_skin: line(""),
            form_edit_title: line(&panel.form_edit_title),
            menu: std::array::from_fn(|i| line(&panel.menu[i])),
            anim: ModPanelAnim::default(),
            deselect: line(&panel.deselect_all),
            deselect_key: line(&panel.deselect_key),
            random: line(&panel.random),
            hint_keys: std::array::from_fn(|i| line(&panel.hint_keys[i])),
            hint_toggle: line(&panel.hint_toggle),
            hint_close_key: line(&panel.hint_close_key),
            hint_close: line(&panel.hint_close),
            setting_lines: labels
                .setting_texts
                .iter()
                .map(|(key, text)| (*key, line(text)))
                .collect(),
            value_slots: (0..MAX_SETTING_ROWS)
                .map(|_| ValueSlot {
                    shown: None,
                    line: line(""),
                })
                .collect(),
            faces: None,
        }
    }

    /// Every line, for the glyphs to request.
    pub(super) fn lines(&self) -> impl Iterator<Item = &Line> {
        [
            &self.title,
            &self.search.line,
            &self.placeholder,
            &self.presets_title,
            &self.save,
            &self.deselect,
            &self.deselect_key,
            &self.random,
            &self.hint_toggle,
            &self.hint_close_key,
            &self.hint_close,
        ]
        .into_iter()
        .chain(&self.column_titles)
        .chain(&self.hint_keys)
        .chain(
            self.effect
                .iter()
                .flat_map(|c| [&c.caption, &c.before, &c.after]),
        )
        .chain(self.acronyms.iter().flatten())
        .chain(self.names.iter().flatten())
        .chain(self.descs.iter().flatten())
        .chain(self.shorts.iter().flatten())
        .chain(self.blocks.iter().flatten())
        .chain(self.multipliers.iter().flatten())
        .chain(self.hotkeys.iter().flatten())
        .chain(self.reasons.iter().flatten())
        .chain(&self.preset_names)
        .chain(self.preset_chips.iter().flatten())
        .chain(&self.preset_skins)
        .chain(&self.form)
        .chain([
            &self.form_name,
            &self.form_skin_name,
            &self.form_edit_title,
            &self.form_preset_skin,
        ])
        .chain(&self.menu)
        .chain(&self.form_chips)
        .chain(self.setting_lines.iter().map(|(_, line)| line))
        .chain(self.value_slots.iter().map(|slot| &slot.line))
    }

    /// The acronym lines, for the selected mods' pills under the list.
    pub(super) fn acronyms(&self) -> &[Vec<Line>] {
        &self.acronyms
    }

    /// Lays the static texts out for `layout` and measures what the layout needs.
    pub(super) fn lay_out(
        &mut self,
        ts: &mut Typesetter,
        theme: &Theme,
        layout: &ModSelectLayout,
    ) -> TileMeasure {
        let faces = Faces::new(theme, layout.scale);
        let m = &theme.mod_mock;
        ts.lay_out_face(&mut self.title, faces.title);
        ts.lay_out_face(&mut self.placeholder, faces.search);
        for chip in &mut self.effect {
            ts.lay_out_face(&mut chip.caption, faces.caption);
        }
        for line in self
            .column_titles
            .iter_mut()
            .chain([&mut self.presets_title])
        {
            ts.lay_out_face(line, faces.column);
        }
        for (i, line) in self.form.iter_mut().enumerate() {
            // The captions are small; the buttons and the choices as the bar's.
            let face = match i {
                FORM_TITLE | FORM_MODS | FORM_SKIN | FORM_DEFAULT_SKIN | FORM_KEEP
                | FORM_CURRENT => faces.skin,
                FORM_NAME => faces.preset,
                _ => faces.bar,
            };
            ts.lay_out_face(line, face);
        }
        ts.lay_out_face(&mut self.form_edit_title, faces.skin);
        for line in &mut self.menu {
            ts.lay_out_face(line, faces.preset);
        }
        for line in self.acronyms.iter_mut().flatten() {
            ts.lay_out_face(line, faces.acronym);
        }
        let tip_room = (m.tip_width - 2.0 * m.tip_pad) * layout.scale;
        for (column, (names, descs)) in self.names.iter_mut().zip(&mut self.descs).enumerate() {
            let hotkey = theme.hotkey_hints && has_hotkey_column(column);
            for (name, desc) in names.iter_mut().zip(descs.iter_mut()) {
                // A long name wraps to a second line within the tile.
                ts.lay_out_ellipsis(name, faces.name, layout.name_width(column, hotkey), 2);
                if !desc.text.is_empty() {
                    ts.lay_out_ellipsis(desc, faces.desc, tip_room, TIP_DESC_LINES);
                }
            }
            // The tooltip has the whole of it: a tile's second line stays one line.
            for short in &mut self.shorts[column] {
                let room = layout.name_width(column, hotkey);
                ts.lay_out_ellipsis(short, faces.desc, room, 1);
            }
        }
        let mut measure = TileMeasure {
            title: self.title.layout.width(),
            ..TileMeasure::default()
        };
        for line in [&mut self.save, &mut self.deselect, &mut self.random] {
            ts.lay_out_face(line, faces.bar);
        }
        ts.lay_out_face(&mut self.deselect_key, faces.key);
        for line in self.hint_keys.iter_mut().chain([&mut self.hint_close_key]) {
            ts.lay_out_face(line, faces.key);
        }
        for line in [&mut self.hint_toggle, &mut self.hint_close] {
            ts.lay_out_face(line, faces.search);
        }
        let key_room = (2.0 * m.bar_pad / 2.0 + m.bar_gap) * layout.scale;
        // "Deselect all" has room for its key only while the key is shown.
        let key = if theme.hotkey_hints {
            key_room + self.deselect_key.layout.width()
        } else {
            0.0
        };
        measure.buttons = [
            self.deselect.layout.width() + key,
            self.random.layout.width(),
        ];
        for (_, line) in &mut self.setting_lines {
            ts.lay_out_face(line, faces.setting);
        }
        for slot in &mut self.value_slots {
            slot.shown = None;
        }
        self.search_for = None;
        self.effect_for = None;
        self.multipliers_for = None;
        self.hotkeys_for = None;
        self.reasons_for = None;
        self.presets_for = None;
        self.form_name_for = None;
        self.form_skin_for = None;
        self.form_chips_for = None;
        self.faces = Some(faces);
        measure
    }

    /// Lays out the texts that follow the state, where it changed.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn refresh(
        &mut self,
        ts: &mut Typesetter,
        snapshot: &ModSelectSnapshot,
        presets: &Arc<[PresetEntry]>,
        skin_in_use: Option<&Arc<str>>,
        layout: &ModSelectLayout,
        theme: &Theme,
        now_ns: u64,
    ) {
        let Some(faces) = &self.faces else {
            return;
        };
        // The save form's name, the skin in use and the chips of the selected mods.
        if let Some(form) = snapshot.save
            && self.form_name_for != Some(form.name)
        {
            self.form_name_for = Some(form.name);
            self.form_name.text.clear();
            self.form_name.text.push_str(form.name.as_str());
            ts.lay_out_face(&mut self.form_name, faces.preset);
        }
        let skin_key = skin_in_use.map_or(0, |s| Arc::as_ptr(s).cast::<u8>() as usize);
        if self.form_skin_for != Some(skin_key) {
            self.form_skin_for = Some(skin_key);
            self.form_skin_name.text.clear();
            if let Some(skin) = skin_in_use {
                self.form_skin_name.text.push_str(skin);
            }
            let room = layout.presets.width * 0.6;
            ts.lay_out_ellipsis(&mut self.form_skin_name, faces.skin, room, 1);
        }
        // The form shows the mods it keeps: the selection for a new preset, the preset's
        // own when it edits one (with its skin).
        let editing = snapshot.save.and_then(|f| f.editing);
        let chips_key = (
            snapshot.active,
            editing,
            Arc::as_ptr(presets).cast::<()>() as usize,
        );
        if self.form_chips_for != Some(chips_key) {
            self.form_chips_for = Some(chips_key);
            let mut chips = self.form_chips.iter_mut();
            match editing.and_then(|i| presets.get(i)) {
                Some(preset) => {
                    for acronym in preset.mods.split_whitespace() {
                        let Some(chip) = chips.next() else { break };
                        chip.text.clear();
                        chip.text.push_str(acronym.split('(').next().unwrap_or(""));
                        ts.lay_out_face(chip, faces.chip);
                    }
                    self.form_preset_skin.text.clear();
                    if let Some(skin) = &preset.skin {
                        self.form_preset_skin.text.push_str(skin);
                    }
                    let room = layout.presets.width * 0.6;
                    ts.lay_out_ellipsis(&mut self.form_preset_skin, faces.skin, room, 1);
                }
                None => {
                    for (column, acronyms) in self.mod_columns.iter().enumerate() {
                        for (index, acronym) in acronyms.iter().enumerate() {
                            if snapshot.active[column] >> index & 1 != 0
                                && let Some(chip) = chips.next()
                            {
                                chip.text.clear();
                                chip.text.push_str(acronym);
                                ts.lay_out_face(chip, faces.chip);
                            }
                        }
                    }
                }
            }
            for chip in chips {
                chip.text.clear();
                ts.lay_out_face(chip, faces.chip);
            }
        }
        if self.search_for != Some(snapshot.search) {
            self.search_for = Some(snapshot.search);
            self.search_type.observe(snapshot.search.as_str(), now_ns);
            self.search.sync(ts, faces.search, snapshot.search.as_str());
        }
        // The numbers count towards what the selection makes of them.
        let (shown, multiplier) = self.roll.update(
            now_ns,
            &snapshot.effect,
            snapshot.total_multiplier,
            !snapshot.open,
            theme,
        );
        let effect_key = effect_key(&snapshot.effect, &shown, multiplier);
        if self.effect_for != Some(effect_key) {
            self.effect_for = Some(effect_key);
            self.changed = write_effect(&mut self.effect, &snapshot.effect, &shown, multiplier);
            for chip in &mut self.effect {
                ts.lay_out_face(&mut chip.before, faces.value_small);
                ts.lay_out_face(&mut chip.after, faces.value);
            }
        }
        if self.multipliers_for != Some(snapshot.multipliers) {
            self.multipliers_for = Some(snapshot.multipliers);
            for (lines, values) in self.multipliers.iter_mut().zip(&snapshot.multipliers) {
                for (line, &value) in lines.iter_mut().zip(values) {
                    line.text.clear();
                    line.text.push('\u{d7}');
                    push_multiplier(&mut line.text, value);
                    // Lazer writes "1.10x"; the mockup puts the sign first.
                    line.text.pop();
                    ts.lay_out_face(line, faces.multiplier);
                }
            }
        }
        if self.hotkeys_for != Some(snapshot.hotkeys) {
            self.hotkeys_for = Some(snapshot.hotkeys);
            for (lines, keys) in self.hotkeys.iter_mut().zip(&snapshot.hotkeys) {
                for (line, &key) in lines.iter_mut().zip(keys) {
                    line.text.clear();
                    if key != 0 {
                        line.text.push(char::from(key));
                    }
                    ts.lay_out_face(line, faces.hotkey);
                }
            }
        }
        if self.reasons_for != Some(snapshot.blockers) {
            self.reasons_for = Some(snapshot.blockers);
            for (column, lines) in self.reasons.iter_mut().enumerate() {
                for (index, line) in lines.iter_mut().enumerate() {
                    line.text.clear();
                    let blockers = snapshot.blockers[column][index];
                    if blockers == 0 {
                        continue;
                    }
                    line.text.push_str(&self.labels.incompatible);
                    let mut first = true;
                    for (c, acronyms) in self.mod_columns.iter().enumerate() {
                        for (i, acronym) in acronyms.iter().enumerate() {
                            let bit = super::mod_select::tile_bit(&self.mod_columns, c, i);
                            if bit.is_some_and(|bit| blockers >> bit & 1 != 0) {
                                line.text.push_str(if first { " " } else { ", " });
                                line.text.push_str(acronym);
                                first = false;
                            }
                        }
                    }
                    let room = (layout.mock.tip_width - 2.0 * layout.mock.tip_pad) * layout.scale;
                    ts.lay_out_ellipsis(line, faces.reason, room, 4);
                    let hotkey = theme.hotkey_hints && has_hotkey_column(column);
                    let block = &mut self.blocks[column][index];
                    block.text.clear();
                    let mods = line.text.strip_prefix(self.labels.incompatible.as_str());
                    block.text.push_str(&self.labels.not_with);
                    block.text.push_str(mods.unwrap_or_default());
                    let room = layout.name_width(column, hotkey);
                    ts.lay_out_ellipsis(block, faces.desc, room, 1);
                }
            }
        }
        let presets_key = Arc::as_ptr(presets).cast::<()>() as usize;
        if self.presets_for != Some(presets_key) {
            self.presets_for = Some(presets_key);
            let room = layout.presets.width - 2.0 * layout.mock.column_pad * layout.scale;
            for (i, preset) in presets.iter().take(MAX_PRESETS).enumerate() {
                let name = &mut self.preset_names[i];
                name.text.clear();
                name.text.push_str(if preset.name.is_empty() {
                    &preset.mods
                } else {
                    &preset.name
                });
                ts.lay_out_ellipsis(name, faces.preset, room * 0.55, 1);
                for (chip, acronym) in self.preset_chips[i]
                    .iter_mut()
                    .zip(preset.mods.split_whitespace().chain(std::iter::repeat("")))
                {
                    chip.text.clear();
                    // A chip names the mod only; its settings stay in the preset.
                    chip.text.push_str(acronym.split('(').next().unwrap_or(""));
                    ts.lay_out_face(chip, faces.chip);
                }
                let skin = &mut self.preset_skins[i];
                skin.text.clear();
                if let Some(name) = &preset.skin {
                    skin.text.push_str(name);
                    if preset.skin_missing {
                        skin.text.push_str(" \u{b7} ");
                        skin.text.push_str(&self.labels.skin_missing);
                    }
                }
                ts.lay_out_ellipsis(skin, faces.skin, room * 0.8, 1);
            }
        }
        // The open settings' values.
        let custom = &snapshot.customise;
        for (slot, row) in self.value_slots.iter_mut().zip(custom.rows()) {
            if let SettingRowKind::Number {
                value, decimals, ..
            } = row.kind
            {
                let key = (value.to_bits(), decimals);
                if slot.shown != Some(key) {
                    slot.shown = Some(key);
                    slot.line.text.clear();
                    let _ = write!(
                        slot.line.text,
                        "{value:.decimals$}{suffix}",
                        decimals = usize::from(decimals),
                        suffix = row.suffix
                    );
                    ts.lay_out_face(&mut slot.line, faces.setting);
                }
            }
        }
    }

    /// The setting label of Fluent key `key`.
    fn setting_text(&self, key: &str) -> Option<&Line> {
        self.setting_lines
            .iter()
            .find_map(|(k, line)| (*k == key).then_some(line))
    }

    /// Draws the panel, `back` of the way in: the screen dims by that much and the panel
    /// rises from below the window as the settings panel comes in from the left (ADR-0242).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw(
        &mut self,
        p: &mut Painter<'_>,
        snapshot: &ModSelectSnapshot,
        presets: &[PresetEntry],
        layout: &ModSelectLayout,
        theme: &Theme,
        back: f32,
        now_ns: u64,
    ) {
        self.anim.update(now_ns, snapshot, theme);
        self.chips.update(
            now_ns,
            self.chip_widths(layout, theme),
            self.changed,
            !snapshot.open,
            theme,
        );
        // Drawn with the settings part of the way open or closed.
        let flow = self
            .accordion
            .flow(now_ns, &snapshot.flow, !snapshot.open, theme);
        let drawn = ModSelectSnapshot { flow, ..*snapshot };
        // The panel's top goes to where the content needs it, as the settings grow.
        let to = layout.lift(&snapshot.flow);
        let ns = Theme::ns(theme.mod_settings_ms);
        if self.lifted.is_none() || !snapshot.open || theme.animations != Animations::Full {
            self.lift = Towards::rest(to, now_ns);
        } else {
            self.lift.aim(to, now_ns, ns, ease_in_out_cubic);
        }
        let dy = self.lift.at(now_ns, ns, ease_in_out_cubic);
        self.lifted = snapshot.open.then_some(dy);
        let layout = layout.lifted(dy).with_page(drawn.flow.page);
        self.tip.update(now_ns, &drawn, theme);
        self.draw_at(p, &drawn, presets, &layout, theme, back, now_ns);
    }

    /// The panel is not drawn: its blocks rise in again when it next opens.
    pub(super) fn rest(&mut self) {
        self.anim.rest();
        // Opened again, the values stand: they do not count up from the last beatmap's.
        self.roll = EffectRoll::default();
        self.chips = ChipShapes::default();
        self.accordion = Accordion::default();
        self.lifted = None;
        self.tip = Tip::default();
    }

    /// How far below its place the panel is, `back` of the way in.
    pub(super) fn rise(layout: &ModSelectLayout, back: f32) -> f32 {
        (1.0 - back.clamp(0.0, 1.0)) * (layout.panel.height + layout.panel.y * 0.25)
    }

    /// Each effect chip's width for its texts.
    fn chip_widths(&self, layout: &ModSelectLayout, theme: &Theme) -> [f32; CHIP_COUNT] {
        let pad = theme.mod_mock.effect_pad * layout.scale;
        std::array::from_fn(|i| {
            let chip = &self.effect[i];
            let mut value = chip.after.layout.width();
            if self.changed[i] {
                value += chip.before.layout.width() + 4.0 * layout.scale;
            }
            2.0 * pad + value.max(chip.caption.layout.width())
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_at(
        &self,
        p: &mut Painter<'_>,
        snapshot: &ModSelectSnapshot,
        presets: &[PresetEntry],
        layout: &ModSelectLayout,
        theme: &Theme,
        back: f32,
        now_ns: u64,
    ) {
        let m = &theme.mod_mock;
        let s = layout.scale;
        let dim = faded(theme.text, 0.62);
        let dimmer = faded(theme.text, 0.42);
        p.layer.set(back);
        // The backdrop: the screen dims, the panel's own plate from its top down.
        (p.rect)(
            &Rect {
                x: 0.0,
                y: 0.0,
                width: layout.panel.width,
                height: layout.panel.y + layout.panel.height,
            },
            theme.mod_backdrop_fill,
            Look::Plain,
        );
        // Everything else is the panel, which rises whole and does not fade.
        p.layer.set(1.0);
        let panel_from = (p.mark)();
        // As see-through as the notifications panel (its fill, the settings panel's).
        let radius = m.panel_radius;
        (p.rect)(
            &Rect {
                height: layout.panel.height + radius * s * 2.0,
                ..layout.panel
            },
            // Opaque: with linear blending even a little show-through leaves the cards'
            // white texts readable.
            Color {
                a: 1.0,
                ..theme.bg[0]
            },
            Look::Radius(radius),
        );
        // The title row: the title, the search box, the effect chips.
        let title_y = layout.title.y + layout.title.height / 2.0;
        (p.text)(&self.title, layout.title.x, title_y, theme.text);
        self.draw_search(p, snapshot, layout, theme, dim, now_ns);
        // The columns; their blocks rise in as the settings' groups do (ADR-0242): the
        // first block of a column one step after the column on its left.
        let mut slot = 0;
        self.draw_presets(p, snapshot, presets, layout, theme, slot, dim);
        // The pages (ADR-0300): only the shown one's columns, but both while they move, cut
        // to the band the columns show in.
        let page = layout.page();
        let window = layout.page_window();
        for column in 0..MAX_COLUMNS {
            let away = (page_of(column) as f32 - page).abs();
            if away >= 1.0 || !layout.has_visible(column, &snapshot.flow) {
                continue;
            }
            // The blocks of the page shown rise in; the other page's take the same steps.
            slot += 1;
            let from = (p.mark)();
            self.draw_column(
                p, snapshot, layout, theme, column, slot, dim, dimmer, now_ns,
            );
            if away > 0.0 {
                (p.clip)(from, window.y, window.y + window.height);
            }
        }
        p.layer.set(1.0);
        // The effect chips are the title's row: they come with it, not on their own.
        self.draw_effect(p, snapshot, layout, theme, dim, now_ns);
        // The bottom row.
        self.draw_bar(p, layout, theme, dim);
        let rise = Self::rise(layout, back);
        if rise > 0.0 {
            (p.transform)(
                panel_from,
                &Affine::about([0.0, 0.0], 1.0, 0.0, [0.0, rise]),
                1.0,
            );
        }
        let _ = (m, s);
    }

    /// Whether a tile's tooltip shows.
    pub(super) fn has_tooltip(&self, now_ns: u64, theme: &Theme) -> bool {
        self.tip.alpha(now_ns, theme) > 0.0
    }

    /// Draws the tooltip of the tile the pointer rests on: what the mod does, and why it
    /// cannot go with the selection. In a layer of its own, over the panel.
    pub(super) fn draw_tooltip(
        &self,
        p: &mut Painter<'_>,
        snapshot: &ModSelectSnapshot,
        layout: &ModSelectLayout,
        theme: &Theme,
        back: f32,
        now_ns: u64,
    ) {
        let alpha = self.tip.alpha(now_ns, theme);
        let Some((column, index)) = self.tip.tile.filter(|_| alpha > 0.0) else {
            return;
        };
        let m = &theme.mod_mock;
        let s = layout.scale;
        let layout = layout
            .lifted(self.lifted.unwrap_or(0.0))
            .with_page(snapshot.flow.page);
        let Some(tile) = layout.tile_rect(column, index, &snapshot.flow) else {
            return;
        };
        let desc = &self.descs[column][index];
        let reason = &self.reasons[column][index];
        let blocked = snapshot.flow.blocked[column] >> index & 1 != 0;
        let (pad, gap) = (m.tip_pad * s, m.tip_gap * s);
        let mut height = 2.0 * pad + desc.layout.height();
        if blocked {
            height += gap + reason.layout.height();
        }
        let width = m.tip_width * s;
        // Under the tile; over it where the bottom row is in the way.
        let under = tile.y + tile.height + gap;
        let y = if under + height > layout.deselect.y {
            tile.y - gap - height
        } else {
            under
        };
        let x = (tile.x + (tile.width - width) / 2.0)
            .min(layout.panel.x + layout.panel.width - width - gap)
            .max(layout.panel.x + gap);
        let area = Rect {
            x,
            y,
            width,
            height,
        };
        let from = (p.mark)();
        p.layer.set(alpha);
        let line = s.max(1.0);
        (p.rect)(
            &Rect {
                x: area.x - line,
                y: area.y - line,
                width: area.width + 2.0 * line,
                height: area.height + 2.0 * line,
            },
            theme.bg[4],
            Look::Radius(m.tile_radius),
        );
        (p.rect)(&area, theme.bg[3], Look::Radius(m.tile_radius));
        let mut top = area.y + pad;
        (p.text)(
            desc,
            area.x + pad,
            top + desc.layout.height() / 2.0,
            theme.text,
        );
        top += desc.layout.height() + gap;
        if blocked {
            (p.text)(
                reason,
                area.x + pad,
                top + reason.layout.height() / 2.0,
                theme.error,
            );
        }
        p.layer.set(1.0);
        let rise = Self::rise(&layout, back);
        if rise > 0.0 {
            (p.transform)(from, &Affine::about([0.0, 0.0], 1.0, 0.0, [0.0, rise]), 1.0);
        }
    }

    /// Draws a preset's open menu, if any, at the panel's opacity `back`. Called after
    /// [`ModPanelView::draw`], in a layer of its own, so that the panel's texts do not show
    /// through it.
    pub(super) fn draw_menu_layer(
        &self,
        p: &mut Painter<'_>,
        snapshot: &ModSelectSnapshot,
        layout: &ModSelectLayout,
        theme: &Theme,
        back: f32,
    ) {
        if let Some(menu) = snapshot.menu {
            let layout = &layout.lifted(self.lifted.unwrap_or(0.0));
            p.layer.set(1.0);
            let from = (p.mark)();
            let dim = faded(theme.text, 0.62);
            self.draw_menu(p, snapshot, &menu, layout, theme, dim);
            let rise = Self::rise(layout, back);
            if rise > 0.0 {
                (p.transform)(from, &Affine::about([0.0, 0.0], 1.0, 0.0, [0.0, rise]), 1.0);
            }
        }
    }

    /// Draws a preset's right-click menu: its rows, the unavailable ones dimmed, Delete in
    /// the error colour with its hold filling the row (ADR-0242).
    fn draw_menu(
        &self,
        p: &mut Painter<'_>,
        snapshot: &ModSelectSnapshot,
        menu: &super::mod_select::PresetMenu,
        layout: &ModSelectLayout,
        theme: &Theme,
        dim: Color,
    ) {
        use super::mod_select::MenuItem;
        let m = &theme.mod_mock;
        let s = layout.scale;
        let plate = layout.menu_rect(menu.at);
        // A thin outline and a shadow-like ring of the backdrop, as the toolbar's popups.
        let ring = 1.0 * s;
        (p.rect)(
            &Rect {
                x: plate.x - ring,
                y: plate.y - ring,
                width: plate.width + 2.0 * ring,
                height: plate.height + 2.0 * ring,
            },
            theme.bg[4],
            Look::Radius(m.tile_radius + 1.0),
        );
        (p.rect)(&plate, theme.bg[2], Look::Radius(m.tile_radius));
        let has_skin = menu.preset < 16 && snapshot.flow.preset_skins >> menu.preset & 1 != 0;
        let any_mods = snapshot.active.iter().any(|&a| a != 0);
        for (item, label) in MenuItem::ALL.iter().zip(&self.menu) {
            let row = layout.menu_row(menu.at, *item);
            let enabled = match item {
                MenuItem::RemoveSkin => has_skin,
                MenuItem::Update => any_mods,
                MenuItem::Edit | MenuItem::Delete => true,
            };
            let hovered = menu.hover == Some(*item) && enabled;
            if hovered {
                (p.rect)(&row, theme.bg[3], Look::Radius(m.tile_radius * 0.8));
            }
            let delete = *item == MenuItem::Delete;
            if delete && menu.hold > 0.0 {
                (p.rect)(
                    &Rect {
                        width: row.width * menu.hold,
                        ..row
                    },
                    faded(theme.error, 0.35),
                    Look::Radius(m.tile_radius * 0.8),
                );
            }
            let ink = if !enabled {
                faded(dim, 0.45)
            } else if delete {
                theme.error
            } else {
                theme.text
            };
            (p.text)(
                label,
                row.x + m.tile_pad_x * s * 0.8,
                row.y + row.height / 2.0,
                ink,
            );
        }
    }

    fn draw_search(
        &self,
        p: &mut Painter<'_>,
        snapshot: &ModSelectSnapshot,
        layout: &ModSelectLayout,
        theme: &Theme,
        dim: Color,
        now_ns: u64,
    ) {
        let m = &theme.mod_mock;
        let s = layout.scale;
        let area = layout.search;
        if snapshot.search_focus {
            // The focus ring: a band of the main colour around the box.
            let ring = 2.0 * s;
            (p.rect)(
                &Rect {
                    x: area.x - ring,
                    y: area.y - ring,
                    width: area.width + 2.0 * ring,
                    height: area.height + 2.0 * ring,
                },
                theme.primary,
                Look::Radius(m.search_radius + 2.0),
            );
        }
        let hover = if snapshot.search_focus {
            0.0
        } else {
            self.anim.button(Button::Search).hover
        };
        let fill = mix(theme.bg[3], theme.bg[2], hover);
        (p.rect)(&area, fill, Look::Radius(m.search_radius));
        let pad = m.bar_pad * s * 0.9;
        let icon = area.height * SEARCH_ICON;
        (p.icon)(
            &Rect {
                x: area.x + pad,
                y: area.y + (area.height - icon) / 2.0,
                width: icon,
                height: icon,
            },
            dim,
            Icon::Search,
        );
        let window = layout.search_text();
        let y = area.y + area.height / 2.0;
        if snapshot.search.is_empty() {
            (p.text)(&self.placeholder, window.x, y, faded(theme.text, 0.42));
        }
        // The text with its selection and caret, as the song search draws them; a box
        // without the keys shows the text alone.
        if snapshot.search_focus {
            // A focused box counts as in use, so its caret blinks even when empty.
            let caret = self.search_type.caret_alpha(now_ns, theme, true);
            (p.edit)(
                &self.search,
                &window,
                y - self.search.line.layout.height() / 2.0,
                snapshot.search_scroll,
                &snapshot.search_sel,
                theme.text,
                Some(caret),
            );
        } else if !snapshot.search.is_empty() {
            (p.text)(
                &self.search.line,
                window.x - snapshot.search_scroll,
                y,
                theme.text,
            );
        }
    }

    fn draw_effect(
        &self,
        p: &mut Painter<'_>,
        snapshot: &ModSelectSnapshot,
        layout: &ModSelectLayout,
        theme: &Theme,
        dim: Color,
        now_ns: u64,
    ) {
        let m = &theme.mod_mock;
        let s = layout.scale;
        let height = m.effect_height * s;
        let y = layout.title.y + (layout.title.height - height) / 2.0;
        let pad = m.effect_pad * s;
        let mut right = layout.effect.x + layout.effect.width;
        // Right to left: the score, then the beatmap's values when a beatmap is selected.
        let chips = if snapshot.effect.shown { 5 } else { 1 };
        for i in (5 - chips..5).rev() {
            let chip = &self.effect[i];
            let width = self.chips.width(i);
            let area = Rect {
                x: right - width,
                y,
                width,
                height,
            };
            if area.x < layout.effect.x {
                break;
            }
            right = area.x - m.effect_gap * s;
            let score = i == 4;
            (p.rect)(
                &area,
                if score { theme.primary } else { theme.bg[2] },
                Look::Radius(m.effect_radius),
            );
            // A short pulse when the value moves, tinted by the direction.
            let (pulse, harder) = self.roll.pulse(i, now_ns, theme);
            if pulse > 0.0 {
                let tint = if harder {
                    theme.mod_multiplier_up
                } else {
                    theme.mod_multiplier_down
                };
                (p.rect)(
                    &area,
                    faded(tint, PULSE_ALPHA * pulse),
                    Look::Radius(m.effect_radius),
                );
            }
            let caption_y = area.y + height * 0.3;
            let value_y = area.y + height * 0.66;
            let caption_ink = if score { faded(theme.text, 0.85) } else { dim };
            (p.text)(&chip.caption, area.x + pad, caption_y, caption_ink);
            let mut x = area.x + pad;
            let before = self.chips.before(i);
            if before > 0.0 && !chip.before.text.is_empty() {
                (p.text)(&chip.before, x, value_y, faded(theme.text, 0.42 * before));
                x += (chip.before.layout.width() + 4.0 * s) * before;
            }
            let ink = if score {
                theme.text
            } else {
                effect_tone(theme, &snapshot.effect, i)
            };
            (p.text)(&chip.after, x, value_y, ink);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_presets(
        &self,
        p: &mut Painter<'_>,
        snapshot: &ModSelectSnapshot,
        presets: &[PresetEntry],
        layout: &ModSelectLayout,
        theme: &Theme,
        slot: usize,
        dim: Color,
    ) {
        let m = &theme.mod_mock;
        let s = layout.scale;
        let flow = &snapshot.flow;
        let dy = 0.0;
        let down = |r: Rect| Rect { y: r.y + dy, ..r };
        let plate = down(layout.column_rect(PRESETS_COLUMN, flow));
        let tint = theme.primary_light;
        let plate_from = (p.mark)();
        self.draw_plate(p, &plate, tint, &self.presets_title, theme, layout);
        self.rise_in(p, plate_from, slot, theme, s);
        let clip = down(layout.column_clip(PRESETS_COLUMN));
        let from = (p.mark)();
        for (i, preset) in presets.iter().take(flow.presets).enumerate() {
            let Some(row) = layout.preset_rect(i, flow).map(down) else {
                continue;
            };
            let feel = self.anim.preset(i);
            let current = self.anim.current(i);
            let row_from = (p.mark)();
            let idle = mix(theme.bg[3], theme.bg[2], feel.hover);
            let fill = mix(mix(tint, theme.bg[2], 0.2), idle, current);
            if current > 0.0 {
                let base = p.layer.get();
                p.layer.set(base * current);
                (p.rect)(&row, tint, Look::Radius(m.tile_radius));
                p.layer.set(base);
            }
            let bar = BAR * s * current;
            (p.rect)(
                &Rect {
                    x: row.x + bar,
                    width: (row.width - bar).max(0.0),
                    ..row
                },
                fill,
                Look::Radius(m.tile_radius),
            );
            let pad = m.tile_pad_x * s;
            // A row with a skin has two lines, placed as on the mockup: the name and its
            // chips a third of the way down, the skin under them.
            let line_y = if preset.skin.is_some() {
                row.y + row.height * 0.34
            } else {
                row.y + m.preset_height * s / 2.0
            };
            (p.text)(&self.preset_names[i], row.x + pad, line_y, theme.text);
            // The chips at the right of the first line.
            let chips = &self.preset_chips[i];
            let chip_pad = 4.5 * s * (768.0 / 1080.0);
            let chip_height = 17.0 * s * (768.0 / 1080.0);
            let gap = 3.0 * s * (768.0 / 1080.0);
            let total: f32 = chips
                .iter()
                .filter(|c| !c.text.is_empty())
                .map(|c| c.layout.width() + 2.0 * chip_pad + gap)
                .sum::<f32>()
                - gap;
            let mut x = row.x + row.width - pad - total.max(0.0);
            for chip in chips.iter().filter(|c| !c.text.is_empty()) {
                let area = Rect {
                    x,
                    y: line_y - chip_height / 2.0,
                    width: chip.layout.width() + 2.0 * chip_pad,
                    height: chip_height,
                };
                (p.rect)(&area, theme.bg[4], Look::Radius(4.0 * (768.0 / 1080.0)));
                (p.text)(chip, area.x + chip_pad, line_y, theme.text);
                x += area.width + gap;
            }
            if preset.skin.is_some() {
                let skin_y = row.y + row.height * 0.73;
                let ink = if preset.skin_missing {
                    theme.warning
                } else {
                    dim
                };
                let icon = m.preset_skin_font * s * 1.1;
                (p.icon)(
                    &Rect {
                        x: row.x + pad,
                        y: skin_y - icon / 2.0,
                        width: icon,
                        height: icon,
                    },
                    ink,
                    Icon::Skin,
                );
                (p.text)(
                    &self.preset_skins[i],
                    row.x + pad + icon * 1.45,
                    skin_y,
                    ink,
                );
            }
            press(p, row_from, &row, feel.scale());
            self.rise_in(p, row_from, slot + 1 + i, theme, s);
        }
        if let (Some(form), Some(parts)) = (snapshot.save, layout.save_form(flow)) {
            self.draw_save_form(p, snapshot, &form, &parts, dy, theme, layout, dim);
        } else if let Some(save) = layout.preset_rect(flow.presets, flow).map(down) {
            let feel = self.anim.button(Button::Save);
            let save_from = (p.mark)();
            // Nothing selected, or no room: nothing to keep, the row is dimmed.
            let any = snapshot.active.iter().any(|&a| a != 0) && flow.presets < MAX_PRESETS;
            // An outline of the column's plate colour: the row is a place, not a preset.
            (p.rect)(&save, theme.bg[4], Look::Radius(m.tile_radius));
            let inset = 1.5 * s * (768.0 / 1080.0);
            (p.rect)(
                &Rect {
                    x: save.x + inset,
                    y: save.y + inset,
                    width: save.width - 2.0 * inset,
                    height: save.height - 2.0 * inset,
                },
                if any {
                    mix(theme.bg[2], theme.bg[1], feel.hover)
                } else {
                    theme.bg[1]
                },
                Look::Radius(m.tile_radius - 1.0),
            );
            (p.text)(
                &self.save,
                save.x + (save.width - self.save.layout.width()) / 2.0,
                save.y + save.height / 2.0,
                if any {
                    mix(theme.text, dim, feel.hover)
                } else {
                    faded(dim, 0.5)
                },
            );
            if any {
                press(p, save_from, &save, feel.scale());
            }
        }
        (p.clip)(from, clip.y, clip.y + clip.height);
    }

    /// A column's plate: the plate, the colour bar on top and the title.
    /// Draws the open save form in place of the "save" row: the name field, the mods it
    /// keeps, the skin choice and the buttons, as on the mockup (ADR-0242).
    #[allow(clippy::too_many_arguments)]
    fn draw_save_form(
        &self,
        p: &mut Painter<'_>,
        snapshot: &ModSelectSnapshot,
        form: &super::mod_select::SaveForm,
        parts: &super::mod_select::SaveFormParts,
        dy: f32,
        theme: &Theme,
        layout: &ModSelectLayout,
        dim: Color,
    ) {
        use super::mod_select::SaveSkin;
        let m = &theme.mod_mock;
        let s = layout.scale;
        let down = |r: &Rect| Rect { y: r.y + dy, ..*r };
        let centre = |r: &Rect| r.y + dy + r.height / 2.0;
        let accent = theme.primary;
        let radius = Look::Radius(m.tile_radius);
        // The form's plate, outlined in the accent.
        let plate = down(&parts.form);
        (p.rect)(&plate, faded(accent, 0.55), radius);
        let inset = 1.5 * s * (768.0 / 1080.0);
        (p.rect)(
            &Rect {
                x: plate.x + inset,
                y: plate.y + inset,
                width: plate.width - 2.0 * inset,
                height: plate.height - 2.0 * inset,
            },
            theme.bg[1],
            Look::Radius(m.tile_radius - 1.0),
        );
        (p.text)(
            if form.editing.is_some() {
                &self.form_edit_title
            } else {
                &self.form[FORM_TITLE]
            },
            parts.caption.x,
            centre(&parts.caption),
            dim,
        );
        // The name field: the accent outline shows it takes the keys.
        let field = down(&parts.name);
        (p.rect)(&field, accent, Look::Radius(m.search_radius));
        (p.rect)(
            &Rect {
                x: field.x + inset,
                y: field.y + inset,
                width: field.width - 2.0 * inset,
                height: field.height - 2.0 * inset,
            },
            theme.bg[2],
            Look::Radius(m.search_radius - 1.0),
        );
        let pad = m.tile_pad_x * s * 0.8;
        let name_y = field.y + field.height / 2.0;
        let caret_x = if form.name.is_empty() {
            (p.text)(
                &self.form[FORM_NAME],
                field.x + pad,
                name_y,
                faded(dim, 0.7),
            );
            field.x + pad
        } else {
            (p.text)(&self.form_name, field.x + pad, name_y, theme.text);
            field.x + pad + self.form_name.layout.width()
        };
        let caret_h = field.height * 0.5;
        (p.rect)(
            &Rect {
                x: caret_x + 1.0,
                y: name_y - caret_h / 2.0,
                width: (1.5 * s * (768.0 / 1080.0)).max(1.0),
                height: caret_h,
            },
            theme.text,
            Look::Plain,
        );
        // The mods it keeps, as chips after their caption.
        let mods_y = centre(&parts.mods);
        (p.text)(&self.form[FORM_MODS], parts.mods.x, mods_y, dim);
        let chip_pad = 4.5 * s * (768.0 / 1080.0);
        let chip_height = 17.0 * s * (768.0 / 1080.0);
        let gap = 3.0 * s * (768.0 / 1080.0);
        let mut x = parts.mods.x + self.form[FORM_MODS].layout.width() + 3.0 * gap;
        for chip in self.form_chips.iter().filter(|c| !c.text.is_empty()) {
            let width = chip.layout.width() + 2.0 * chip_pad;
            if x + width > parts.mods.x + parts.mods.width {
                break;
            }
            (p.rect)(
                &Rect {
                    x,
                    y: mods_y - chip_height / 2.0,
                    width,
                    height: chip_height,
                },
                theme.bg[4],
                Look::Radius(4.0 * (768.0 / 1080.0)),
            );
            (p.text)(chip, x + chip_pad, mods_y, theme.text);
            x += width + gap;
        }
        // The skin: its caption, the two choices, the skin a preset would keep.
        (p.text)(
            &self.form[FORM_SKIN],
            parts.skin_caption.x,
            centre(&parts.skin_caption),
            dim,
        );
        let current_ok = snapshot.skin_in_use;
        for (rect, label, on, hover, enabled) in [
            (
                &parts.keep,
                &self.form[FORM_KEEP],
                form.skin == SaveSkin::Keep,
                ModHover::SaveKeep,
                true,
            ),
            (
                &parts.current,
                &self.form[FORM_CURRENT],
                form.skin == SaveSkin::Current,
                ModHover::SaveCurrent,
                current_ok,
            ),
        ] {
            let area = down(rect);
            let fill = if on {
                accent
            } else if snapshot.hover == hover && enabled {
                theme.bg[3]
            } else {
                theme.bg[2]
            };
            (p.rect)(&area, fill, Look::Radius(m.tile_radius * 0.8));
            let ink = if on {
                theme.text
            } else if enabled {
                dim
            } else {
                faded(dim, 0.45)
            };
            (p.text)(
                label,
                area.x + (area.width - label.layout.width()) / 2.0,
                area.y + area.height / 2.0,
                ink,
            );
        }
        let skin_y = centre(&parts.skin);
        let icon = m.preset_skin_font * s * 1.1;
        let shown = form.skin == SaveSkin::Current && current_ok;
        // Editing with "Don't change": the skin the preset keeps, if any.
        let kept = form.editing.is_some() && !shown;
        let skin_line = if kept {
            &self.form_preset_skin
        } else if current_ok {
            &self.form_skin_name
        } else {
            &self.form[FORM_DEFAULT_SKIN]
        };
        let ink = if shown || kept { theme.text } else { dim };
        if !(kept && skin_line.text.is_empty()) {
            (p.icon)(
                &Rect {
                    x: parts.skin.x,
                    y: skin_y - icon / 2.0,
                    width: icon,
                    height: icon,
                },
                ink,
                Icon::Skin,
            );
            (p.text)(skin_line, parts.skin.x + icon * 1.45, skin_y, ink);
        }
        // The buttons: Cancel, and Save in the accent.
        for (rect, label, primary, hover) in [
            (
                &parts.cancel,
                &self.form[FORM_CANCEL],
                false,
                ModHover::SaveCancel,
            ),
            (
                &parts.save,
                &self.form[FORM_SAVE],
                true,
                ModHover::SaveConfirm,
            ),
        ] {
            let area = down(rect);
            let hovered = snapshot.hover == hover;
            let fill = match (primary, hovered) {
                (true, false) => accent,
                (true, true) => theme.primary_light,
                (false, false) => theme.bg[3],
                (false, true) => theme.bg[4],
            };
            (p.rect)(&area, fill, Look::Radius(m.tile_radius));
            (p.text)(
                label,
                area.x + (area.width - label.layout.width()) / 2.0,
                area.y + area.height / 2.0,
                theme.text,
            );
        }
    }

    fn draw_plate(
        &self,
        p: &mut Painter<'_>,
        plate: &Rect,
        tint: Color,
        title: &Line,
        theme: &Theme,
        layout: &ModSelectLayout,
    ) {
        let m = &theme.mod_mock;
        let s = layout.scale;
        let bar = m.column_bar * s;
        (p.rect)(
            &Rect {
                height: bar,
                ..*plate
            },
            tint,
            Look::Radius(m.column_bar / 2.0),
        );
        let header = m.column_header * s;
        (p.text)(
            title,
            plate.x + HEADER_INSET * s,
            plate.y + bar + (header - bar) / 2.0,
            theme.text,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_column(
        &self,
        p: &mut Painter<'_>,
        snapshot: &ModSelectSnapshot,
        layout: &ModSelectLayout,
        theme: &Theme,
        column: usize,
        slot: usize,
        dim: Color,
        dimmer: Color,
        now_ns: u64,
    ) {
        let m = &theme.mod_mock;
        let s = layout.scale;
        let flow = &snapshot.flow;
        let dy = 0.0;
        let down = |r: Rect| Rect { y: r.y + dy, ..r };
        let kind = column_kind(column);
        let tint = theme.mod_column_tints[kind];
        let plate = down(layout.column_rect(column, flow));
        let plate_from = (p.mark)();
        self.draw_plate(p, &plate, tint, &self.column_titles[kind], theme, layout);
        self.rise_in(p, plate_from, slot, theme, s);
        let mut block = slot;
        let clip = down(layout.column_clip(column));
        let from = (p.mark)();
        // The tile whose settings' rows the snapshot holds: open, or just closed.
        let rows_of = snapshot.customise.tile;
        for index in 0..layout.count(column) {
            let Some(tile) = layout.tile_rect(column, index, flow).map(down) else {
                continue;
            };
            if tile.y > clip.y + clip.height || tile.y + tile.height < clip.y {
                // Out of the column's view; the settings under it may still show.
                if flow_under(flow, column, index) <= 0.0 {
                    continue;
                }
            }
            let on = snapshot.active[column] >> index & 1 != 0;
            let blocked = snapshot.flow.blocked[column] >> index & 1 != 0;
            let hovered = matches!(snapshot.hover, ModHover::Tile(c, i) | ModHover::Gear(c, i) if (c, i) == (column, index));
            let configurable = snapshot.configurable[column] >> index & 1 != 0;
            let settings = layout.under_rect(column, index, flow).map(down);
            // An incompatible tile that is off is dimmed whole (ADR-0242).
            let faded_by = if blocked && !on { 0.38 } else { 1.0 };
            let base = p.layer.get();
            p.layer.set(base * faded_by);
            let tile_from = (p.mark)();
            // The colours follow the eased amounts: lit by the pointer, on (ADR-0242).
            let feel = self.anim.tile(column, index);
            let lit = self.anim.on(column, index);
            let _ = hovered;
            // `mix(a, b, t)` is `t` of `a`.
            let idle = mix(theme.bg[3], theme.bg[2], feel.hover);
            let fill = mix(mix(tint, theme.bg[2], 0.24), idle, lit);
            // The tile and its open settings are one plate; an active one is edged in its
            // column's colour.
            let plate = match settings {
                Some(area) => Rect {
                    height: tile.height + area.height,
                    ..tile
                },
                None => tile,
            };
            let edge = EDGE * s;
            if lit > 0.0 {
                p.layer.set(base * faded_by * lit);
                (p.rect)(&plate, tint, Look::Radius(m.tile_radius));
                p.layer.set(base * faded_by);
            }
            let inside = |r: Rect| Rect {
                x: r.x + edge * lit,
                y: r.y + edge * lit,
                width: (r.width - 2.0 * edge * lit).max(0.0),
                height: (r.height - 2.0 * edge * lit).max(0.0),
            };
            match settings {
                Some(area) => {
                    let under = mix(tint, theme.bg[1], 0.1);
                    (p.rect)(&inside(plate), under, Look::Radius(m.tile_radius - 1.0));
                    (p.rect)(
                        &inside(Rect {
                            height: tile.height + m.tile_radius * s,
                            ..tile
                        }),
                        fill,
                        Look::Radius(m.tile_radius - 1.0),
                    );
                    // The tile's lower corners go under the settings' plate.
                    (p.rect)(
                        &inside(Rect {
                            y: area.y,
                            height: (area.height - m.tile_radius * s).max(0.0),
                            ..area
                        }),
                        under,
                        Look::Plain,
                    );
                }
                None => (p.rect)(&inside(tile), fill, Look::Radius(m.tile_radius - 1.0)),
            }
            // The acronym square.
            let square = layout.square_rect(&tile);
            let acronym = &self.acronyms[column][index];
            (p.rect)(
                &square,
                crate::mod_sign::plate(theme, column),
                Look::Radius(m.tile_square_radius),
            );
            (p.text)(
                acronym,
                square.x + (square.width - acronym.layout.width()) / 2.0,
                square.y + square.height / 2.0,
                tint,
            );
            // The name over a few words, then the hotkey, the multiplier and the gear.
            let centre = tile.y + tile.height / 2.0;
            let text_x = square.x + square.width + m.tile_text_gap * s;
            let name = &self.names[column][index];
            let under = if blocked && !on {
                &self.blocks[column][index]
            } else {
                &self.shorts[column][index]
            };
            // A name on two lines takes the room of both.
            if under.text.is_empty() || name.layout.lines().len() > 1 {
                (p.text)(name, text_x, centre, theme.text);
            } else {
                let half = (name.layout.height() + under.layout.height()) / 2.0;
                let name_y = centre - half + name.layout.height() / 2.0;
                let under_y = centre + half - under.layout.height() / 2.0;
                (p.text)(name, text_x, name_y, theme.text);
                (p.text)(under, text_x, under_y, mix(theme.text, dim, 0.6 * lit));
            }
            let multiplier = &self.multipliers[column][index];
            let gear = layout.gear_rect(&tile);
            let right = gear.x - 2.0 * s;
            (p.text)(
                multiplier,
                right - multiplier.layout.width(),
                centre,
                mix(theme.text, dim, lit),
            );
            let hotkey = &self.hotkeys[column][index];
            if theme.hotkey_hints && !hotkey.text.is_empty() {
                let width = m.tile_key_width * s;
                let height = width;
                let area = Rect {
                    x: right - m.tile_multiplier_width * s - m.tile_pad_x * s - width,
                    y: centre - height / 2.0,
                    width,
                    height,
                };
                let border = mix(faded(tint, 0.6), theme.bg[4], lit);
                (p.rect)(&area, border, Look::Radius(4.0 * (768.0 / 1080.0)));
                let line = 1.0 * s * (768.0 / 1080.0);
                (p.rect)(
                    &Rect {
                        x: area.x + line,
                        y: area.y + line,
                        width: area.width - 2.0 * line,
                        height: area.height - 2.0 * line,
                    },
                    fill,
                    Look::Radius(3.0 * (768.0 / 1080.0)),
                );
                (p.text)(
                    hotkey,
                    area.x + (area.width - hotkey.layout.width()) / 2.0,
                    centre,
                    mix(theme.text, dimmer, lit),
                );
            }
            if configurable {
                let glow = if flow
                    .settings
                    .is_some_and(|(c, i, _)| (c, i) == (column, index))
                {
                    1.0
                } else {
                    self.anim.gear(column, index)
                };
                if glow > 0.0 {
                    let base_layer = p.layer.get();
                    p.layer.set(base_layer * glow);
                    (p.rect)(&gear, theme.bg[4], Look::Radius(m.tile_square_radius));
                    p.layer.set(base_layer);
                }
                let icon = gear.width * 0.62;
                (p.icon)(
                    &Rect {
                        x: gear.x + (gear.width - icon) / 2.0,
                        y: gear.y + (gear.height - icon) / 2.0,
                        width: icon,
                        height: icon,
                    },
                    mix(theme.text, faded(theme.text, 0.42), glow),
                    Icon::Gear,
                );
            }
            // A press and a toggle give the tile a little pop; not with its settings open.
            let scale = self.anim.tile_scale(column, index);
            if settings.is_none() && (scale - 1.0).abs() > 1.0e-4 {
                let [cx, cy] = tile.centre();
                (p.transform)(
                    tile_from,
                    &Affine::about([cx, cy], scale, 0.0, [0.0, 0.0]),
                    1.0,
                );
            }
            if let Some(area) = settings
                && rows_of == (column, index)
            {
                let rows_from = (p.mark)();
                let lit = self.accordion.fade(rows_of, now_ns, theme);
                let base_layer = p.layer.get();
                p.layer.set(base_layer * lit);
                self.draw_settings(p, snapshot, layout, theme, area, tint, dim);
                p.layer.set(base_layer);
                (p.clip)(rows_from, area.y, area.y + area.height);
            }
            block += 1;
            self.rise_in(p, tile_from, block, theme, s);
            p.layer.set(base);
        }
        (p.clip)(from, clip.y, clip.y + clip.height);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_settings(
        &self,
        p: &mut Painter<'_>,
        snapshot: &ModSelectSnapshot,
        layout: &ModSelectLayout,
        theme: &Theme,
        area: Rect,
        tint: Color,
        dim: Color,
    ) {
        let custom = &snapshot.customise;
        let settings =
            super::mod_select::CustomisationLayout::new(area, &theme.mod_mock, layout.scale);
        let rows = custom.rows();
        for (index, row) in rows.iter().enumerate() {
            if row.is_header() {
                continue;
            }
            let rect = settings.row_rect(rows, index);
            if index == custom.selected || custom.hover == Some(index) {
                let pad = 6.0 * layout.scale * (768.0 / 1080.0);
                (p.rect)(
                    &Rect {
                        x: rect.x - pad,
                        width: rect.width + 2.0 * pad,
                        ..rect
                    },
                    faded(
                        theme.text,
                        if index == custom.selected {
                            0.06
                        } else {
                            0.035
                        },
                    ),
                    Look::Radius(6.0 * (768.0 / 1080.0)),
                );
            }
            let number = matches!(row.kind, SettingRowKind::Number { .. });
            let label = settings.label_rect(&rect, number);
            if let Some(text) = self.setting_text(row.label) {
                (p.text)(text, label.x, label.y + label.height / 2.0, theme.text);
            }
            match row.kind {
                SettingRowKind::Header => {}
                SettingRowKind::Number {
                    value,
                    min,
                    max,
                    unset,
                    ..
                } => {
                    let slider = settings.slider(&rect);
                    let fraction = if max > min {
                        ((value - min) / (max - min)).clamp(0.0, 1.0) as f32
                    } else {
                        0.0
                    };
                    let value_line = &self.value_slots[index].line;
                    (p.text)(
                        value_line,
                        slider.value.x + slider.value.width - value_line.layout.width(),
                        slider.value.y + slider.value.height / 2.0,
                        if unset { dim } else { theme.text },
                    );
                    (p.rect)(&slider.track, theme.bg[3], Look::Pill);
                    let filled = Rect {
                        width: slider.track.width * fraction,
                        ..slider.track
                    };
                    (p.rect)(
                        &filled,
                        if unset { faded(tint, 0.5) } else { tint },
                        Look::Pill,
                    );
                    let knob = settings.knob();
                    let centre = [
                        filled.x + filled.width,
                        slider.track.y + slider.track.height / 2.0,
                    ];
                    let halo = knob * 1.6;
                    (p.rect)(
                        &Rect {
                            x: centre[0] - halo / 2.0,
                            y: centre[1] - halo / 2.0,
                            width: halo,
                            height: halo,
                        },
                        faded(tint, 0.3),
                        Look::Pill,
                    );
                    (p.rect)(
                        &Rect {
                            x: centre[0] - knob / 2.0,
                            y: centre[1] - knob / 2.0,
                            width: knob,
                            height: knob,
                        },
                        theme.text,
                        Look::Pill,
                    );
                }
                SettingRowKind::Toggle { value } => {
                    let toggle = settings.toggle(&rect);
                    (p.rect)(
                        &toggle.track,
                        if value { tint } else { theme.bg[3] },
                        Look::Pill,
                    );
                    let pad = toggle.track.height * 0.18;
                    let size = toggle.track.height - 2.0 * pad;
                    let travel = toggle.track.width - 2.0 * pad - size;
                    (p.rect)(
                        &Rect {
                            x: toggle.track.x + pad + if value { travel } else { 0.0 },
                            y: toggle.track.y + pad,
                            width: size,
                            height: size,
                        },
                        if value { theme.text } else { dim },
                        Look::Pill,
                    );
                }
                SettingRowKind::Choice {
                    index: chosen,
                    count,
                    values,
                } => {
                    let control = settings.choice(&rect);
                    (p.rect)(&control, theme.bg[3], Look::Radius(7.0 * (768.0 / 1080.0)));
                    let name = chosen
                        .filter(|&i| i < count.min(values.len()))
                        .and_then(|i| self.setting_text(values[i]));
                    if let Some(name) = name {
                        (p.text)(
                            name,
                            control.x + (control.width - name.layout.width()) / 2.0,
                            control.y + control.height / 2.0,
                            theme.text,
                        );
                    }
                }
            }
        }
    }

    fn draw_bar(&self, p: &mut Painter<'_>, layout: &ModSelectLayout, theme: &Theme, dim: Color) {
        let m = &theme.mod_mock;
        let s = layout.scale;
        let pad = m.bar_pad * s;
        for (area, label, hover, button) in [
            (
                layout.deselect,
                &self.deselect,
                ModHover::Deselect,
                Button::Deselect,
            ),
            (
                layout.random,
                &self.random,
                ModHover::Random,
                Button::Random,
            ),
        ] {
            let feel = self.anim.button(button);
            let from = (p.mark)();
            (p.rect)(
                &area,
                mix(theme.bg[3], theme.bg[2], feel.hover),
                Look::Radius(m.tile_radius - 2.0),
            );
            let y = area.y + area.height / 2.0;
            (p.text)(label, area.x + pad, y, theme.text);
            if hover == ModHover::Deselect && theme.hotkey_hints {
                let key = &self.deselect_key;
                let kp = 5.0 * s * (768.0 / 1080.0);
                let badge = Rect {
                    x: area.x + area.width - pad - key.layout.width() - 2.0 * kp + kp,
                    y: y - key.layout.height() * 0.65,
                    width: key.layout.width() + 2.0 * kp,
                    height: key.layout.height() * 1.3,
                };
                (p.rect)(&badge, theme.bg[3], Look::Radius(5.0 * (768.0 / 1080.0)));
                (p.text)(key, badge.x + kp, y, dim);
            }
            press(p, from, &area, feel.scale());
        }
        // The arrow to the other page (ADR-0300): down on the first, up on the second.
        let area = layout.page_button;
        if area.width > 0.0 {
            let feel = self.anim.button(Button::Page);
            let from = (p.mark)();
            (p.rect)(
                &area,
                mix(theme.bg[3], theme.bg[2], feel.hover),
                Look::Radius(m.tile_radius - 2.0),
            );
            let side = area.height * 0.5;
            let icon = Rect {
                x: area.x + (area.width - side) / 2.0,
                y: area.y + (area.height - side) / 2.0,
                width: side,
                height: side,
            };
            let up = layout.page() >= 0.5;
            (p.icon)(
                &icon,
                theme.text,
                if up { Icon::ChevronUp } else { Icon::Chevron },
            );
            press(p, from, &area, feel.scale());
        }
        if !theme.hotkey_hints {
            return;
        }
        // The key hints at the right: "Q…P A…L Z…M toggle · Esc close".
        let kp = 7.0 * s * (768.0 / 1080.0);
        let gap = 6.0 * s * (768.0 / 1080.0);
        let y = layout.hint.y + layout.hint.height / 2.0;
        let mut x = layout.hint.x + layout.hint.width;
        let mut word = |line: &Line, x: &mut f32| {
            *x -= line.layout.width();
            (p.text)(line, *x, y, dim);
            *x -= gap;
        };
        word(&self.hint_close, &mut x);
        let badge = |line: &Line, x: &mut f32, p: &mut Painter<'_>| {
            let width = line.layout.width() + 2.0 * kp;
            *x -= width;
            let area = Rect {
                x: *x,
                y: y - line.layout.height() * 0.7,
                width,
                height: line.layout.height() * 1.4,
            };
            (p.rect)(&area, theme.bg[3], Look::Radius(5.0 * (768.0 / 1080.0)));
            (p.text)(line, area.x + kp, y, theme.text);
            *x -= gap;
        };
        let _ = &word;
        badge(&self.hint_close_key, &mut x, p);
        x -= gap;
        x -= self.hint_toggle.layout.width();
        (p.text)(&self.hint_toggle, x, y, dim);
        x -= gap;
        for key in self.hint_keys.iter().rev() {
            badge(key, &mut x, p);
        }
    }
}

/// The colour of effect chip `index`'s new value: the multiplier's tones, by whether the
/// mods made the value harder (higher) or easier.
fn effect_tone(theme: &Theme, effect: &ModEffect, index: usize) -> Color {
    let [before, after] = match index {
        0 => effect.stars,
        1 => effect.approach_rate,
        2 => effect.circle_size,
        3 => effect.bpm,
        _ => return theme.text,
    };
    if after.is_nan() || (after - before).abs() < 1e-6 {
        theme.text
    } else if after > before {
        theme.mod_multiplier_up
    } else {
        theme.mod_multiplier_down
    }
}

/// What the chips' texts depend on, by bits (so a value not known does not count as new).
fn effect_key(effect: &ModEffect, shown: &ModEffect, multiplier: f64) -> [u64; 16] {
    let pairs = |e: &ModEffect| {
        [
            e.stars[1],
            e.approach_rate[1],
            e.overall_difficulty[1],
            e.circle_size[1],
            e.drain_rate[1],
            e.bpm[1],
            e.length_ms[1],
        ]
    };
    let mut key = [0; 16];
    let befores = [
        effect.stars[0],
        effect.approach_rate[0],
        effect.overall_difficulty[0],
        effect.circle_size[0],
        effect.drain_rate[0],
        effect.bpm[0],
        effect.length_ms[0],
    ];
    for (slot, value) in key
        .iter_mut()
        .zip(befores.into_iter().chain(pairs(shown)).chain([multiplier]))
    {
        *slot = value.to_bits();
    }
    // Whether the targets differ from the beatmap decides which values before show.
    for (i, (before, after)) in befores.into_iter().zip(pairs(effect)).enumerate() {
        key[15] |= u64::from(!after.is_nan() && (after - before).abs() >= 0.005) << i;
    }
    key[15] |= u64::from(effect.shown) << 8;
    key
}

/// Writes the effect chips' values: "2.42 →" before and "4.10" after, the AR / OD and CS /
/// HP pairs, the BPM and length after the speed, the score multiplier. The numbers after are
/// `shown`'s (on their way to `effect`'s). Returns which chips show their value before.
fn write_effect(
    chips: &mut [EffectChip; 5],
    effect: &ModEffect,
    shown: &ModEffect,
    multiplier: f64,
) -> [bool; CHIP_COUNT] {
    let changed = |pair: [f64; 2]| !pair[1].is_nan() && (pair[1] - pair[0]).abs() >= 0.005;
    let mut with_before = [false; CHIP_COUNT];
    for chip in chips.iter_mut() {
        chip.after.text.clear();
    }
    let [stars, pairs_ar, pairs_cs, bpm, score] = chips;
    // Stars.
    let after = if shown.stars[1].is_nan() {
        effect.stars[0]
    } else {
        shown.stars[1]
    };
    // A value before stays written while its chip hides it, so that it fades out whole.
    if changed(effect.stars) {
        stars.before.text.clear();
        let _ = write!(stars.before.text, "{:.2} \u{2192}", effect.stars[0]);
        with_before[0] = true;
    }
    if after.is_nan() {
        stars.after.text.push('\u{2013}');
    } else {
        let _ = write!(stars.after.text, "{after:.2}");
    }
    // AR / OD and CS / HP: the first value's change is shown, as on the mockup.
    for (at, chip, first, second, now) in [
        (
            1,
            pairs_ar,
            effect.approach_rate,
            effect.overall_difficulty,
            [shown.approach_rate[1], shown.overall_difficulty[1]],
        ),
        (
            2,
            pairs_cs,
            effect.circle_size,
            effect.drain_rate,
            [shown.circle_size[1], shown.drain_rate[1]],
        ),
    ] {
        if changed(first) || changed(second) {
            chip.before.text.clear();
            push_number(&mut chip.before.text, first[0]);
            chip.before.text.push_str(" \u{2192}");
            with_before[at] = true;
        }
        push_number(&mut chip.after.text, now[0]);
        chip.after.text.push_str(" / ");
        push_number(&mut chip.after.text, now[1]);
    }
    // Not known until the beatmap's statistics are read.
    if shown.bpm[1].is_nan() || shown.length_ms[1].is_nan() {
        bpm.after.text.push('\u{2013}');
    } else {
        let _ = write!(bpm.after.text, "{:.0}", shown.bpm[1].round());
        bpm.after.text.push_str(" \u{b7} ");
        let seconds = (shown.length_ms[1].max(0.0) / 1000.0).round() as u64;
        let _ = write!(bpm.after.text, "{}:{:02}", seconds / 60, seconds % 60);
    }
    score.after.text.push('\u{d7}');
    push_multiplier(&mut score.after.text, multiplier);
    score.after.text.pop();
    with_before
}

/// A difficulty value with one decimal, without a trailing ".0".
fn push_number(text: &mut String, value: f64) {
    let tenths = (value * 10.0).round();
    if tenths % 10.0 == 0.0 {
        let _ = write!(text, "{:.0}", tenths / 10.0);
    } else {
        let _ = write!(text, "{:.1}", tenths / 10.0);
    }
}

/// The opacity of an effect chip's pulse at its strongest.
const PULSE_ALPHA: f32 = 0.45;

/// Most lines a mod's description wraps to in its tooltip.
const TIP_DESC_LINES: u32 = 8;

/// How far a column's title stands in from its bar's end, and how wide an active tile's
/// edge is, mockup units.
const HEADER_INSET: f32 = 4.0 * (768.0 / 1080.0);
const EDGE: f32 = 1.5 * (768.0 / 1080.0);

/// The tooltip of the tile the pointer rests on: after the settings' tooltips' delay it
/// fades in, and it moves on to another tile without fading again.
#[derive(Clone, Copy, Debug, Default)]
struct Tip {
    tile: Option<(usize, usize)>,
    /// When the pointer came to rest; `None` once it left.
    since_ns: Option<u64>,
    shown: Towards,
}

impl Tip {
    fn update(&mut self, now_ns: u64, snapshot: &ModSelectSnapshot, theme: &Theme) {
        let over = match snapshot.hover {
            ModHover::Tile(c, i) | ModHover::Gear(c, i) => Some((c, i)),
            _ => None,
        }
        .filter(|&tile| {
            // Not over the open settings' tile, a menu or the save form's typing.
            snapshot.menu.is_none() && snapshot.flow.settings.map(|(c, i, _)| (c, i)) != Some(tile)
        });
        let fade = Theme::ns(theme.tooltip_fade_ms);
        let visible = self.alpha(now_ns, theme) > 0.0;
        match over {
            Some(tile) => {
                if self.tile != Some(tile) {
                    self.tile = Some(tile);
                    // A tooltip already up moves on at once.
                    self.since_ns = Some(if visible {
                        now_ns.saturating_sub(Theme::ns(theme.tooltip_delay_ms))
                    } else {
                        now_ns
                    });
                }
                if self.since_ns.is_none() {
                    self.since_ns = Some(now_ns);
                }
                let due = self
                    .since_ns
                    .is_some_and(|at| now_ns >= at + Theme::ns(theme.tooltip_delay_ms));
                self.shown
                    .aim(f32::from(u8::from(due)), now_ns, fade, ease_in_out_cubic);
            }
            None => {
                self.since_ns = None;
                self.shown.aim(0.0, now_ns, fade, ease_in_out_cubic);
            }
        }
    }

    fn alpha(&self, now_ns: u64, theme: &Theme) -> f32 {
        self.shown
            .at(now_ns, Theme::ns(theme.tooltip_fade_ms), ease_in_out_cubic)
    }
}

/// The height of the settings open or closing under a tile of the drawn flow.
fn flow_under(flow: &Flow, column: usize, index: usize) -> f32 {
    [flow.settings, flow.closing]
        .into_iter()
        .flatten()
        .filter(|&(c, i, _)| (c, i) == (column, index))
        .map(|(_, _, height)| height)
        .sum()
}

/// How wide the bar at the left edge of a selected tile or preset is, in mockup units.
const BAR: f32 = 4.0 * (768.0 / 1080.0);

/// A selected plate: the plate in `tint`, then its fill moved in by the bar's `width` from
/// the left. As CSS's `inset 4px 0 0` draws it, the bar follows the plate's rounded
/// corners, as on the mockup's active tiles.
impl ModPanelView {
    /// Moves what was drawn since `from` (the `n`th block) to where its rise stands as the
    /// panel opens, and fades it by as much.
    fn rise_in(&self, p: &mut Painter<'_>, from: (usize, usize), n: usize, theme: &Theme, s: f32) {
        let (dy, alpha) = self.anim.wave(n, theme);
        if dy != 0.0 || alpha < 1.0 {
            (p.transform)(
                from,
                &Affine::about([0.0, 0.0], 1.0, 0.0, [0.0, dy * s]),
                alpha,
            );
        }
    }
}

/// Draws what was drawn since `from` (a button `area`) at `scale` about its centre: the press
/// feedback.
fn press(p: &mut Painter<'_>, from: (usize, usize), area: &Rect, scale: f32) {
    if (scale - 1.0).abs() > 1.0e-4 {
        let [cx, cy] = area.centre();
        (p.transform)(from, &Affine::about([cx, cy], scale, 0.0, [0.0, 0.0]), 1.0);
    }
}

/// `a` over `b` at `amount` of `a`.
fn mix(a: Color, b: Color, amount: f32) -> Color {
    let t = amount.clamp(0.0, 1.0);
    Color {
        r: a.r * t + b.r * (1.0 - t),
        g: a.g * t + b.g * (1.0 - t),
        b: a.b * t + b.b * (1.0 - t),
        a: a.a * t + b.a * (1.0 - t),
    }
}

/// What the panel draws with: the screen's shapes and texts, placed, faded and clipped as
/// the rest of the screen.
/// What [`Painter::transform`] calls: the mark, the map and the opacity.
pub(super) type Transform<'a> = dyn FnMut((usize, usize), &Affine, f32) + 'a;

/// What [`Painter::edit`] calls: the field, its window, the line's top, the scroll, the
/// selection, the ink and the caret's opacity.
pub(super) type EditField<'a> =
    dyn FnMut(&EditLineView, &Rect, f32, f32, &Selection, Color, Option<f32>) + 'a;

pub(super) struct Painter<'a> {
    pub rect: &'a mut dyn FnMut(&Rect, Color, Look),
    /// A line at `x`, centred on `y`.
    pub text: &'a mut dyn FnMut(&Line, f32, f32, Color),
    pub icon: &'a mut dyn FnMut(&Rect, Color, Icon),
    /// A text field's selection, text and caret.
    pub edit: &'a mut EditField<'a>,
    /// Where the shapes and the texts end now.
    pub mark: &'a dyn Fn() -> (usize, usize),
    /// Cuts what was drawn since a mark to the band `top..bottom`.
    pub clip: &'a mut dyn FnMut((usize, usize), f32, f32),
    /// The layer's opacity.
    pub layer: &'a Cell<f32>,
    /// Moves and scales what was drawn since a mark, and multiplies its opacity.
    pub transform: &'a mut Transform<'a>,
}

#[cfg(test)]
mod tests {
    use super::super::mod_select::ModSelect;
    use super::*;

    #[test]
    fn a_tooltip_waits_for_the_pointer_to_rest_and_moves_on_without_waiting() {
        const MS: u64 = 1_000_000;
        let theme = Theme::default();
        let mut panel = ModSelect::new([
            &["EZ", "NF"],
            &["HR"],
            &[],
            &[],
            &[],
            &[],
            &[],
            &[],
            &[],
            &[],
        ]);
        panel.open();
        let mut snapshot = panel.snapshot();
        let mut tip = Tip::default();
        snapshot.hover = ModHover::Tile(0, 0);
        tip.update(MS, &snapshot, &theme);
        let delay = theme.tooltip_delay_ms as u64 * MS;
        tip.update(MS + delay / 2, &snapshot, &theme);
        assert_eq!(tip.alpha(MS + delay / 2, &theme), 0.0);
        tip.update(MS + delay, &snapshot, &theme);
        let later = MS + delay + 1_000 * MS;
        tip.update(later, &snapshot, &theme);
        assert_eq!(tip.alpha(later, &theme), 1.0);
        // The next tile takes it over at once; leaving fades it away.
        snapshot.hover = ModHover::Tile(0, 1);
        tip.update(later + MS, &snapshot, &theme);
        assert_eq!(
            (tip.tile, tip.alpha(later + MS, &theme)),
            (Some((0, 1)), 1.0)
        );
        snapshot.hover = ModHover::None;
        tip.update(later + 2 * MS, &snapshot, &theme);
        assert_eq!(tip.alpha(later + 1_000 * MS, &theme), 0.0);
    }
}
