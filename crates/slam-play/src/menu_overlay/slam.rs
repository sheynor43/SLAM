//! The SLAM pause and fail redesign (ADR-0210).

use std::fmt::Write;

use super::*;
use slam_render::shape::Shape;
use slam_render::sprite::Affine;
use slam_text::{Align, Icon, push_icon};
use slam_ui::anim::ease_in_cubic;
use slam_ui::key_hints::{self, HintPlace, MAX_HINTS};
use slam_ui::theme::typography as type_scale;

const BUTTON_RADIUS: f32 = 11.0;
const SIDE_PAD: f32 = 17.0;
const ICON_SIDE: f32 = 20.0;
const CHIP_PAD: f32 = 8.0;
const CHIP_GAP: f32 = 6.0;
const CHIP_HEIGHT: f32 = 22.0;
const CHIP_VALUE_GAP: f32 = 2.5;
const SLAM_DIM_ALPHA: f32 = 0.84;

/// The SLAM menu uses a larger display title than regular screen headings.
const DISPLAY_TITLE: f32 = type_scale::XXXL * 1.45;

/// How long the menu takes to go when the player leaves the play, in its own ms.
const EXIT_MS: f32 = 400.0;

/// The menu's parts, each leaving its own way ([`SlamView::leaving`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Leaving {
    Title,
    Subtitle,
    Chips,
    Progress,
    Hints,
    /// A button and its place in the column.
    Button(MenuButton, usize),
}

/// The middle of a box.
fn middle(at: [f32; 2], size: [f32; 2]) -> [f32; 2] {
    [at[0] + size[0] / 2.0, at[1] + size[1] / 2.0]
}

fn icon(button: MenuButton) -> Icon {
    match button {
        MenuButton::Continue => Icon::Play,
        MenuButton::Retry => Icon::Reset,
        MenuButton::Quit => Icon::External,
        MenuButton::SaveReplay => Icon::Save,
        MenuButton::Practice => Icon::Play,
    }
}

fn button_colour(theme: &Theme, button: MenuButton) -> Color {
    match button {
        MenuButton::Continue | MenuButton::SaveReplay => theme.accent,
        MenuButton::Retry => theme.warning,
        MenuButton::Quit => theme.error,
        MenuButton::Practice => theme.info,
    }
}

fn at_alpha(colour: Color, alpha: f32) -> Color {
    Color {
        a: colour.a * alpha,
        ..colour
    }
}

fn fit_heading(
    context: &mut LayoutContext,
    registry: &FontRegistry,
    text: &mut Text,
    mut style: TextStyle,
    width: f32,
    room: f32,
) {
    style.max_width = Some(width);
    text.shape(context, registry, &style);
    if text.layout.height() > room {
        style.size *= room / text.layout.height();
        text.shape(context, registry, &style);
    }
}

#[derive(Debug, Clone)]
struct Text {
    source: String,
    layout: Layout,
}

impl Text {
    fn new(source: &str) -> Self {
        Self {
            source: source.to_owned(),
            // Every character may wrap individually at the smallest window size.
            layout: Layout::with_capacity(source.len().max(48), source.len().max(1)),
        }
    }

    fn shape(&mut self, context: &mut LayoutContext, registry: &FontRegistry, style: &TextStyle) {
        context.layout_into(registry, &self.source, style, &mut self.layout);
    }
}

pub(super) struct SlamView {
    registry: Arc<FontRegistry>,
    family: FamilyId,
    context: LayoutContext,
    titles: [Text; 2],
    buttons: [Text; 5],
    save: [Text; 3],
    unavailable: Text,
    /// The line of key hints of the pause and of the fail menu: each key and its label.
    hints: [Vec<(Text, Text)>; 2],
    details: Text,
    key_hints: [Text; 5],
    /// Pause: retries, accuracy, current combo and misses. Fail: accuracy, max combo and misses.
    chips: [InfoLine; 5],
    failure: Template,
    subtitle: Text,
    time: Text,
    chip_rows: [[f32; 2]; 4],
    chip_height: f32,
    title_width: f32,
    details_width: f32,
    key: Option<ViewKey>,
    /// How far the menu has gone after the player left, 0 to 1.
    exit: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ViewKey {
    frame: [u32; 3],
    kind: MenuKind,
    info: SlamMenuInfo,
    retries: u32,
    progress: u8,
    accuracy: u64,
    title_scale: u32,
    button_scale: u32,
    info_scale: u32,
    save_scale: u32,
    button_width: u32,
    save_width: u32,
}

impl SlamView {
    pub(super) fn new(registry: Arc<FontRegistry>, labels: &MenuLabels) -> Self {
        let family = registry.family(UI_FAMILY).unwrap_or(FamilyId(u32::MAX));
        let failure = Template::new(&labels.fail_progress);
        let mut subtitle = Text::new(&labels.fail_progress);
        subtitle.source.reserve(failure.len() + 64);
        subtitle.layout = Layout::with_capacity(failure.len() + 64, failure.len() + 64);
        let mut time = Text::new("");
        time.source.reserve(48);
        let mut view = Self {
            registry,
            family,
            context: LayoutContext::new(),
            titles: [Text::new(&labels.paused), Text::new(&labels.failed)],
            buttons: [
                Text::new(&labels.continue_button),
                Text::new(&labels.retry_button),
                Text::new(&labels.quit_button),
                Text::new(&labels.save_replay),
                Text::new(&labels.practice_button),
            ],
            save: [
                Text::new(&labels.save_replay),
                Text::new(&labels.replay_saved),
                Text::new(&labels.replay_unavailable),
            ],
            unavailable: Text::new(&labels.practice_hint),
            hints: [&labels.pause_keys, &labels.fail_keys].map(|line| {
                line.iter()
                    .map(|(key, label)| (Text::new(key), Text::new(label)))
                    .collect()
            }),
            details: Text::new(""),
            key_hints: [
                Text::new("Esc"),
                Text::new("`"),
                Text::new("Ctrl+`"),
                Text::new("F1"),
                Text::new("Esc"),
            ],
            chips: [
                InfoLine::new(&labels.retry_count),
                InfoLine::new(&labels.accuracy),
                InfoLine::new(&labels.combo),
                InfoLine::new(&labels.max_combo),
                InfoLine::new(&labels.misses),
            ],
            failure,
            subtitle,
            time,
            chip_rows: [[0.0; 2]; 4],
            chip_height: 0.0,
            title_width: 0.0,
            details_width: 0.0,
            key: None,
            exit: 0.0,
        };
        // Pre-shape static strings, all numeric glyphs, and both title styles off the hot path.
        for kind in [MenuKind::Pause, MenuKind::Fail] {
            let mut menu = MenuSnapshot {
                kind,
                style: MenuStyle::Slam,
                info: MenuInfo {
                    retries: u32::MAX,
                    progress: 100,
                    accuracy: 1.0,
                },
                slam_info: SlamMenuInfo {
                    elapsed_seconds: u32::MAX,
                    duration_seconds: u32::MAX,
                    combo: u32::MAX,
                    max_combo: u32::MAX,
                    misses: u32::MAX,
                    miss_progress: [0; 2],
                },
                ..Default::default()
            };
            view.update(1024.0, 768.0, &menu);
            let warm = TextStyle::new(view.family, BOLD, type_scale::MD);
            for line in &mut view.chips {
                view.context.layout_into(
                    &view.registry,
                    "0123456789.%x0123456789",
                    &warm,
                    &mut line.warm,
                );
            }
            // Also prepare the longest suffix and full decimal accuracy glyphs.
            menu.info.accuracy = 0.9876;
            view.update(1024.0, 768.0, &menu);
        }
        // Warm the same labels at extreme custom HUD proportions, which may force wrapping.
        let mut menu = MenuSnapshot {
            kind: MenuKind::Fail,
            style: MenuStyle::Slam,
            ..Default::default()
        };
        menu.placement.buttons.scale = [0.01, 2.0];
        menu.placement.save.scale = [0.01, 2.0];
        view.update(1024.0, 768.0, &menu);
        view
    }

    /// How far the menu has gone after the player left the play, 0 to 1.
    pub(super) fn set_exit(&mut self, exit: f32) {
        self.exit = exit.clamp(0.0, 1.0);
    }

    /// Where `part` is on its way out, `None` while the menu stays: the headings fly up, the
    /// buttons to the sides in turn, the pressed one swells and melts, what is under them
    /// falls (`docs/design/mockups/polish/exit.html`, C). `centre` is the part's own.
    fn leaving(&self, part: Leaving, centre: [f32; 2], height: f32) -> Option<(Affine, [f32; 4])> {
        if self.exit <= 0.0 {
            return None;
        }
        let ms = self.exit * EXIT_MS;
        let gone = |start: f32, length: f32| ease_in_cubic((ms - start) / length);
        let unit = height / 1080.0;
        let moved = |x: f32, y: f32, p: f32| {
            (
                Affine::about(centre, 1.0, 0.0, [x * unit * p, y * unit * p]),
                [1.0, 1.0, 1.0, 1.0 - p],
            )
        };
        Some(match part {
            Leaving::Chips => moved(0.0, -300.0, gone(0.0, 340.0)),
            Leaving::Subtitle => moved(0.0, -360.0, gone(20.0, 340.0)),
            Leaving::Title => moved(0.0, -420.0, gone(40.0, 340.0)),
            Leaving::Progress => moved(0.0, 320.0, gone(20.0, 320.0)),
            Leaving::Hints => moved(0.0, 140.0, gone(0.0, 280.0)),
            Leaving::Button(MenuButton::Quit, _) => {
                let p = gone(0.0, 360.0);
                let alpha = 1.0 - ((p - 0.3) / 0.7).max(0.0);
                (
                    Affine::about(centre, 1.0 + 0.35 * p, 0.0, [0.0; 2]),
                    [1.0, 1.0, 1.0, alpha],
                )
            }
            Leaving::Button(_, index) => {
                let side = if index % 2 == 0 { -1100.0 } else { 1100.0 };
                moved(side, 0.0, gone(35.0 * index as f32, 320.0))
            }
        })
    }

    pub(super) fn set_song_details(&mut self, text: &str) {
        self.details = Text::new(text);
        // Warm both wrapped and unwrapped shaping before the view reaches a frame.
        let mut style = TextStyle::new(self.family, INFO_WEIGHT, type_scale::BASE);
        self.details
            .shape(&mut self.context, &self.registry, &style);
        style.max_width = Some(8.0);
        style.align = Align::Center;
        self.details
            .shape(&mut self.context, &self.registry, &style);
        self.key = None;
    }

    pub(super) fn max_glyphs(&self) -> usize {
        self.titles
            .iter()
            .chain(&self.buttons)
            .chain(&self.save)
            .chain(self.hints.iter().flatten().flat_map(|(k, l)| [k, l]))
            .chain(&self.key_hints)
            .chain([&self.unavailable, &self.details])
            .map(|text| text.source.len())
            .sum::<usize>()
            + self
                .chips
                .iter()
                .map(|line| line.template.len() + WARM_NUMBER.len())
                .sum::<usize>()
            + self.failure.len()
            + 80 // timestamps, fail percentage, icons
    }

    pub(super) fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        let texts = self
            .titles
            .iter()
            .chain(&self.buttons)
            .chain(&self.save)
            .chain(self.hints.iter().flatten().flat_map(|(k, l)| [k, l]))
            .chain(&self.key_hints)
            .chain([&self.unavailable, &self.details, &self.subtitle, &self.time]);
        let missing = texts
            .map(|text| &text.layout)
            .chain(
                self.chips
                    .iter()
                    .flat_map(|line| [&line.prefix, &line.suffix, &line.warm]),
            )
            .flat_map(Layout::glyphs)
            .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), slam_text::Glyph::Pending))
            .count();
        missing
            + [Icon::Play, Icon::Reset, Icon::External, Icon::Save]
                .into_iter()
                .flat_map(|icon| [GlyphKey::icon(icon, false), GlyphKey::icon(icon, true)])
                .filter(|key| matches!(glyphs.glyph(*key), slam_text::Glyph::Pending))
                .count()
    }

    fn chip_indices(kind: MenuKind) -> &'static [usize] {
        match kind {
            MenuKind::Pause => &[0, 1, 2, 4],
            MenuKind::Fail => &[1, 3, 4],
        }
    }

    pub(super) fn update(&mut self, width: f32, height: f32, menu: &MenuSnapshot) {
        let layout = MenuLayout::of(width, height, menu);
        let scale = layout.scale;
        if scale <= 0.0 {
            return;
        }
        let p = layout.placement;
        let key = ViewKey {
            frame: [width.to_bits(), height.to_bits(), scale.to_bits()],
            kind: menu.kind,
            info: menu.slam_info,
            retries: menu.info.retries,
            progress: menu.info.progress,
            accuracy: menu.info.accuracy.to_bits(),
            title_scale: text_scale(&p.title).to_bits(),
            button_scale: text_scale(&p.buttons).to_bits(),
            info_scale: text_scale(&p.info).to_bits(),
            save_scale: text_scale(&p.save).to_bits(),
            button_width: layout.button_width.to_bits(),
            save_width: layout.save_button(width).1[0].to_bits(),
        };
        if self.key == Some(key) {
            return;
        }
        self.key = Some(key);
        let info = menu.slam_info;
        // Values are stored in fixed-size buffers and the templates are preallocated.
        let percentage = number_text(format_args!("{}%", menu.info.progress));
        self.failure
            .write(percentage.as_str(), &mut self.subtitle.source);
        let fail = number_text(format_args!(
            "{}:{:02} · ",
            info.elapsed_seconds / 60,
            info.elapsed_seconds % 60
        ));
        // Insert time before the localized percentage. `insert_str` reuses the reserved capacity.
        self.subtitle.source.insert_str(0, fail.as_str());
        self.time.source.clear();
        let _ = write!(
            &mut self.time.source,
            "{}:{:02} / {}:{:02}",
            info.elapsed_seconds / 60,
            info.elapsed_seconds % 60,
            info.duration_seconds / 60,
            info.duration_seconds % 60
        );
        let time_style = TextStyle::new(
            self.family,
            INFO_WEIGHT,
            type_scale::MD * scale * text_scale(&p.info),
        );
        self.time
            .shape(&mut self.context, &self.registry, &time_style);

        let body = TextStyle::new(
            self.family,
            INFO_WEIGHT,
            type_scale::BASE * scale * text_scale(&p.info),
        );
        let bold = TextStyle::new(self.family, BOLD, body.size);
        let numbers = [
            number_text(format_args!("{}", menu.info.retries)),
            format_accuracy(menu.info.accuracy),
            number_text(format_args!("{}x", info.combo)),
            number_text(format_args!("{}x", info.max_combo)),
            number_text(format_args!("{}", info.misses)),
        ];
        for (line, number) in self.chips.iter_mut().zip(numbers) {
            self.context.layout_into(
                &self.registry,
                &line.template.prefix,
                &body,
                &mut line.prefix,
            );
            self.context.layout_into(
                &self.registry,
                &line.template.suffix,
                &body,
                &mut line.suffix,
            );
            self.context
                .layout_into(&self.registry, number.as_str(), &bold, &mut line.number);
        }
        self.layout_chips(menu.kind, &layout);
        self.layout_headings(&layout);

        let button_scale = scale * text_scale(&p.buttons);
        let save_scale = scale * text_scale(&p.save);
        let mut button_style = TextStyle::new(self.family, BOLD, type_scale::XL * button_scale);
        button_style.max_width = Some((layout.button_width - 130.0 * button_scale).max(1.0));
        for button in &mut self.buttons {
            button.shape(&mut self.context, &self.registry, &button_style);
        }
        let mut save_style = TextStyle::new(self.family, BOLD, type_scale::XL * save_scale);
        save_style.max_width = Some((layout.save_button(width).1[0] - 100.0 * save_scale).max(1.0));
        for save in &mut self.save {
            save.shape(&mut self.context, &self.registry, &save_style);
        }
        let mut small = TextStyle::new(self.family, INFO_WEIGHT, type_scale::SM * button_scale);
        small.max_width = button_style.max_width;
        let mut explanation = small;
        explanation.size = type_scale::BASE * button_scale;
        self.unavailable
            .shape(&mut self.context, &self.registry, &explanation);
        for hint in &mut self.key_hints {
            hint.shape(&mut self.context, &self.registry, &small);
        }
        let key = TextStyle::new(self.family, BOLD, key_hints::KEY_SIZE * scale);
        let label = TextStyle::new(self.family, INFO_WEIGHT, key_hints::LABEL_SIZE * scale);
        for (name, what) in self.hints.iter_mut().flatten() {
            name.shape(&mut self.context, &self.registry, &key);
            what.shape(&mut self.context, &self.registry, &label);
        }
    }

    /// Long song and difficulty names wrap within the available region above the chips.
    /// At exceptional lengths, widen first and reduce only the overflowing heading's
    /// optical size, so all of its lines remain in the viewport.
    fn layout_headings(&mut self, layout: &MenuLayout) {
        let scale = layout.scale;
        let position = layout.placement.title;
        let title_scale = scale * text_scale(&position);
        let ideal_width = (SLAM_BUTTON_WIDTH * 1.5 * scale).min(layout.window[0] * 0.9);
        let available = (layout.info_y - self.chip_height / 2.0 - 24.0 * scale).max(scale);
        let mut title_style =
            TextStyle::new(self.family, type_scale::CAPS, DISPLAY_TITLE * title_scale);
        title_style.max_width = Some(ideal_width);
        title_style.align = Align::Center;
        let title_room = (available * 0.45).max(scale);
        for title in &mut self.titles {
            fit_heading(
                &mut self.context,
                &self.registry,
                title,
                title_style,
                ideal_width,
                title_room,
            );
        }
        self.title_width = ideal_width;
        let tallest = self
            .titles
            .iter()
            .map(|title| title.layout.height())
            .fold(0.0, f32::max);
        let detail_room = (available - tallest).max(scale);
        let mut detail_style =
            TextStyle::new(self.family, INFO_WEIGHT, type_scale::BASE * title_scale);
        detail_style.max_width = Some(ideal_width);
        detail_style.align = Align::Center;
        self.details
            .shape(&mut self.context, &self.registry, &detail_style);
        self.subtitle
            .shape(&mut self.context, &self.registry, &detail_style);
        // Both views share their horizontal alignment container.
        self.details_width = if self
            .details
            .layout
            .height()
            .max(self.subtitle.layout.height())
            > detail_room
        {
            layout.window[0] * 0.9
        } else {
            ideal_width
        };
        for detail in [&mut self.details, &mut self.subtitle] {
            fit_heading(
                &mut self.context,
                &self.registry,
                detail,
                detail_style,
                self.details_width,
                detail_room,
            );
        }
    }

    fn chip_width(&self, chip: usize, scale: f32) -> f32 {
        let line = &self.chips[chip];
        let separators =
            u8::from(!line.template.prefix.is_empty()) + u8::from(!line.template.suffix.is_empty());
        line.width() + f32::from(separators) * CHIP_VALUE_GAP * scale
    }

    fn layout_chips(&mut self, kind: MenuKind, layout: &MenuLayout) {
        let s = layout.scale * text_scale(&layout.placement.info);
        let gap = CHIP_GAP * s;
        let pad = CHIP_PAD * s;
        let max_width = (layout.window[0] * 0.9).min(SLAM_BUTTON_WIDTH * 1.5 * s);
        let indices = Self::chip_indices(kind);
        let mut x = 0.0f32;
        let mut row = 0usize;
        let mut row_start = 0usize;
        let mut row_width = 0.0f32;
        let h = CHIP_HEIGHT * s;
        for (index, &chip) in indices.iter().enumerate() {
            let width = self.chip_width(chip, s) + 2.0 * pad;
            if index > row_start && x + width > max_width {
                for position in &mut self.chip_rows[row_start..index] {
                    position[0] -= row_width / 2.0;
                }
                row += 1;
                row_start = index;
                x = 0.0;
            }
            self.chip_rows[index] = [x, row as f32 * (h + gap)];
            row_width = x + width;
            x += width + gap;
        }
        for position in &mut self.chip_rows[row_start..indices.len()] {
            position[0] -= row_width / 2.0;
        }
        self.chip_height = (row + 1) as f32 * h + row as f32 * gap;
    }

    fn chip_rect(&self, layout: &MenuLayout, index: usize, chip: usize) -> ([f32; 2], [f32; 2]) {
        let s = layout.scale * text_scale(&layout.placement.info);
        let [dx, dy] = self.chip_rows[index];
        let size = [
            self.chip_width(chip, s) + 2.0 * CHIP_PAD * s,
            CHIP_HEIGHT * s,
        ];
        let centre = [
            layout.window[0] / 2.0 + dx + size[0] / 2.0,
            layout.info_y - self.chip_height / 2.0 + dy + size[1] / 2.0,
        ];
        let at = layout
            .place_text(&layout.placement.info, centre, size)
            .unwrap_or_default();
        (at, size)
    }

    fn progress_rect(layout: &MenuLayout) -> ([f32; 2], [f32; 2]) {
        let rect = layout.slam_progress;
        layout
            .placement
            .info
            .place(rect.0, rect.1, layout.window[0], layout.window[1])
    }

    fn button_area(
        menu: &MenuSnapshot,
        layout: &MenuLayout,
        index: usize,
        now: u64,
        alpha: f32,
    ) -> ([f32; 2], [f32; 2], f32) {
        let (mut at, mut size) = layout.button(index);
        let button = menu.buttons()[index];
        let select = selection(menu, index, now);
        let grown = 1.0 + 0.03 * select;
        let previous = size;
        size = size.map(|v| v * grown);
        at[0] -= (size[0] - previous[0]) / 2.0;
        at[1] -= (size[1] - previous[1]) / 2.0;
        let part = if button == MenuButton::SaveReplay {
            &layout.placement.save
        } else {
            &layout.placement.buttons
        };
        let appearance = if menu.full_motion && menu.visible {
            let stagger = index as f32 * 0.10;
            ((alpha - stagger) / (1.0 - stagger)).clamp(0.0, 1.0)
        } else {
            alpha
        };
        if menu.full_motion {
            at[1] += 10.0 * layout.scale * (1.0 - appearance);
        }
        (
            at,
            size,
            part_alpha(part, appearance) * if menu.enabled(button) { 1.0 } else { 0.67 },
        )
    }

    pub(super) fn push_shapes(
        &self,
        batch: &mut ShapeBatch,
        menu: &MenuSnapshot,
        now: u64,
        white: AtlasRegion,
        alpha: f32,
        layout: &MenuLayout,
    ) {
        let theme = Theme::new(menu.scheme, 1.0).with_effects(menu.effects);
        let s = layout.scale;
        if s <= 0.0 {
            return;
        }
        let height = layout.window[1];
        let background = part_alpha(&layout.placement.background, alpha);
        if background > 0.0 {
            let dim = mix(Color::BLACK, theme.bg[0], 0.5);
            batch.push_shape(&Shape::new(
                white.texture,
                white.uv,
                [0.0, 0.0],
                layout.window,
                at_alpha(dim, SLAM_DIM_ALPHA * background),
            ));
            if menu.kind == MenuKind::Fail {
                // A subdued red wash over the dimmed field, even when glow is disabled.
                batch.push_shape(&Shape::new(
                    white.texture,
                    white.uv,
                    [0.0, 0.0],
                    layout.window,
                    at_alpha(theme.error, 0.09 * background),
                ));
            }
        }
        let info_alpha = part_alpha(&layout.placement.info, alpha);
        if info_alpha > 0.0 {
            for (index, &chip) in Self::chip_indices(menu.kind).iter().enumerate() {
                let (at, size) = self.chip_rect(layout, index, chip);
                let first = batch.len();
                batch.push_shape(&Shape {
                    radius: 7.0 * s,
                    ..Shape::new(
                        white.texture,
                        white.uv,
                        at,
                        size,
                        at_alpha(theme.bg[2], 0.94 * info_alpha),
                    )
                });
                if let Some((map, tint)) = self.leaving(Leaving::Chips, middle(at, size), height) {
                    batch.transform_from(first, &map, tint);
                }
            }
            let (at, size) = Self::progress_rect(layout);
            let first = batch.len();
            let track = Shape {
                radius: size[1] / 2.0,
                ..Shape::new(
                    white.texture,
                    white.uv,
                    at,
                    size,
                    at_alpha(theme.bg[4], info_alpha),
                )
            };
            let colour = if menu.kind == MenuKind::Fail {
                theme.error
            } else {
                theme.accent
            };
            batch.push_shape_with_left_fill(
                &track,
                size[0] * f32::from(menu.info.progress) / 100.0,
                at_alpha(colour, info_alpha),
            );
            // The pause keeps to how far the play is; where it went wrong is for its end.
            let marks = if menu.kind == MenuKind::Fail {
                0..101
            } else {
                0..0
            };
            for progress in marks {
                if menu.slam_info.miss_progress[progress / 64] & (1u64 << (progress % 64)) == 0 {
                    continue;
                }
                let left = at[0] + size[0] * progress as f32 / 100.0;
                batch.push_shape(&Shape::new(
                    white.texture,
                    white.uv,
                    [left - s * 0.6, at[1] - s * 2.0],
                    [1.2 * s, size[1] + s * 4.0],
                    at_alpha(theme.error, info_alpha),
                ));
            }
            if let Some((map, tint)) = self.leaving(Leaving::Progress, middle(at, size), height) {
                batch.transform_from(first, &map, tint);
            }
        }
        for (index, &button) in menu.buttons().iter().enumerate() {
            let (at, size, opacity) = Self::button_area(menu, layout, index, now, alpha);
            if opacity <= 0.0 {
                continue;
            }
            let first = batch.len();
            let place = at;
            let colour = button_colour(&theme, button);
            let t = selection(menu, index, now);
            let fill = mix(theme.bg[1], colour, t * 0.4);
            let shape = Shape {
                radius: BUTTON_RADIUS * s,
                ..Shape::new(
                    white.texture,
                    white.uv,
                    at,
                    size,
                    at_alpha(fill, 0.96 * opacity),
                )
            };
            if menu.effects {
                batch.push_shape(&Shape {
                    glow: 12.0 * s,
                    shadow: true,
                    phase: 6.0 * s,
                    colour: at_alpha(Color::BLACK, 0.45 * opacity),
                    ..shape
                });
                if t > 0.0 {
                    batch.push_shape(&Shape {
                        glow: 15.0 * s,
                        colour: at_alpha(colour, t * 0.35 * opacity),
                        ..shape
                    });
                }
            }
            // Continue goes as Retry and Quit do, with the menu, without its fill running
            // across (ADR-0249): the play comes back at once.
            let press = if menu.pressed == Some(button) && button != MenuButton::Continue {
                menu.press_fill.value_at(now)
            } else {
                0.0
            };
            let band = (3.5 * s).max(size[0] * press);
            batch.push_shape_with_left_fill(&shape, band, at_alpha(colour, opacity));
            if t > 0.0 {
                batch.push_shape(&Shape {
                    outline: 1.5 * s,
                    colour: at_alpha(colour, t * opacity),
                    ..shape
                });
            }
            if menu.hotkey_hints
                && let Some(hint) = self.key_hint(menu.kind, button)
            {
                let pad = 5.0 * s;
                let box_size = [hint.width() + 2.0 * pad, hint.height() + 2.0 * s];
                let at = [
                    at[0] + size[0] - SIDE_PAD * s - box_size[0],
                    at[1] + (size[1] - box_size[1]) / 2.0,
                ];
                batch.push_shape(&Shape {
                    radius: 4.0 * s,
                    outline: s * 0.7,
                    ..Shape::new(
                        white.texture,
                        white.uv,
                        at,
                        box_size,
                        at_alpha(theme.bg[4], opacity),
                    )
                });
            }
            let part = Leaving::Button(button, index);
            if let Some((map, tint)) = self.leaving(part, middle(place, size), height) {
                batch.transform_from(first, &map, tint);
            }
        }
        if menu.hotkey_hints {
            let (places, count, [left, mid]) = self.hint_line(menu.kind, layout);
            let first = batch.len();
            for place in &places[..count] {
                batch.push_shape(&Shape {
                    radius: key_hints::PLATE_RADIUS * s,
                    ..Shape::new(
                        white.texture,
                        white.uv,
                        [
                            left + place.plate_x,
                            mid - key_hints::PLATE_HEIGHT * s / 2.0,
                        ],
                        [place.plate_width, key_hints::PLATE_HEIGHT * s],
                        at_alpha(theme.bg[3], alpha),
                    )
                });
            }
            if let Some((map, tint)) = self.leaving(Leaving::Hints, [0.0; 2], height) {
                batch.transform_from(first, &map, tint);
            }
        }
    }

    /// The line of key hints of `kind`: each hint's place, how many fit, the line's left
    /// edge and its middle.
    fn hint_line(
        &self,
        kind: MenuKind,
        layout: &MenuLayout,
    ) -> ([HintPlace; MAX_HINTS], usize, [f32; 2]) {
        let s = layout.scale;
        let line = &self.hints[usize::from(kind == MenuKind::Fail)];
        let mut widths = [[0.0; 2]; MAX_HINTS];
        for (slot, (key, label)) in widths.iter_mut().zip(line) {
            *slot = [key.layout.width(), label.layout.width()];
        }
        let n = line.len().min(MAX_HINTS);
        let mut places = [HintPlace::default(); MAX_HINTS];
        let (count, width) = key_hints::place(&widths[..n], s, layout.window[0] * 0.9, &mut places);
        let at = [
            (layout.window[0] - width) / 2.0,
            layout.window[1] - 24.0 * s - key_hints::PLATE_HEIGHT * s / 2.0,
        ];
        (places, count, at)
    }

    fn key_hint(&self, kind: MenuKind, button: MenuButton) -> Option<&Layout> {
        let index = match button {
            MenuButton::Continue => 0,
            MenuButton::Retry => 1,
            MenuButton::Quit => {
                if kind == MenuKind::Fail {
                    4
                } else {
                    2
                }
            }
            MenuButton::SaveReplay => 3,
            MenuButton::Practice => return None,
        };
        Some(&self.key_hints[index].layout)
    }

    pub(super) fn push_text(
        &self,
        batch: &mut SpriteBatch,
        menu: &MenuSnapshot,
        now: u64,
        glyphs: &mut GlyphCache,
        alpha: f32,
        layout: &MenuLayout,
    ) -> TextStats {
        let mut stats = TextStats::default();
        let theme = Theme::new(menu.scheme, 1.0).with_effects(menu.effects);
        let muted = at_alpha(theme.text, 0.72);
        let s = layout.scale;
        if s <= 0.0 {
            return stats;
        }
        let height = layout.window[1];
        let mut text = |layout: &Layout,
                        position: [f32; 2],
                        colour: Color,
                        glyphs: &mut GlyphCache,
                        batch: &mut SpriteBatch| {
            let result = push_layout(batch, layout, position, colour, glyphs);
            stats.drawn += result.drawn;
            stats.pending += result.pending;
        };
        let title_alpha = part_alpha(&layout.placement.title, alpha);
        let subtitle = if menu.kind == MenuKind::Pause {
            &self.details.layout
        } else {
            &self.subtitle.layout
        };
        let title = &self.titles[usize::from(menu.kind == MenuKind::Fail)].layout;
        if title_alpha > 0.0 {
            let subtitle_y =
                layout.info_y - self.chip_height / 2.0 - 8.0 * s - subtitle.height() / 2.0;
            let title_y = subtitle_y - subtitle.height() / 2.0 - title.height() / 2.0 - 5.0 * s;
            if let Some(at) = layout.place_text(
                &layout.placement.title,
                [layout.window[0] / 2.0, title_y],
                [self.title_width, title.height()],
            ) {
                let colour = if menu.kind == MenuKind::Fail {
                    theme.error
                } else {
                    theme.text
                };
                let first = batch.len();
                text(title, at, at_alpha(colour, title_alpha), glyphs, batch);
                if let Some((map, tint)) = self.leaving(Leaving::Title, at, height) {
                    batch.transform_from(first, &map, tint);
                }
            }
            if let Some(at) = layout.place_text(
                &layout.placement.title,
                [layout.window[0] / 2.0, subtitle_y],
                [self.details_width, subtitle.height()],
            ) {
                let first = batch.len();
                text(subtitle, at, at_alpha(muted, title_alpha), glyphs, batch);
                if let Some((map, tint)) = self.leaving(Leaving::Subtitle, at, height) {
                    batch.transform_from(first, &map, tint);
                }
            }
        }
        let info_alpha = part_alpha(&layout.placement.info, alpha);
        if info_alpha > 0.0 {
            for (index, &chip) in Self::chip_indices(menu.kind).iter().enumerate() {
                let line = &self.chips[chip];
                let (at, size) = self.chip_rect(layout, index, chip);
                let first = batch.len();
                let chip_scale = s * text_scale(&layout.placement.info);
                let mut x = at[0] + (size[0] - self.chip_width(chip, chip_scale)) / 2.0;
                for (part_index, (part, colour)) in [
                    (&line.prefix, muted),
                    (&line.number, theme.text),
                    (&line.suffix, muted),
                ]
                .into_iter()
                .enumerate()
                {
                    if (part_index == 1 && !line.template.prefix.is_empty())
                        || (part_index == 2 && !line.template.suffix.is_empty())
                    {
                        x += CHIP_VALUE_GAP * chip_scale;
                    }
                    text(
                        part,
                        [x, at[1] + (size[1] - part.height()) / 2.0],
                        at_alpha(colour, info_alpha),
                        glyphs,
                        batch,
                    );
                    x += part.width();
                }
                if let Some((map, tint)) = self.leaving(Leaving::Chips, middle(at, size), height) {
                    batch.transform_from(first, &map, tint);
                }
            }
            let (at, size) = Self::progress_rect(layout);
            let y = at[1] + size[1] + 4.0 * s;
            let first = batch.len();
            text(
                &self.time.layout,
                [at[0], y],
                at_alpha(muted, info_alpha),
                glyphs,
                batch,
            );
            if let Some((map, tint)) = self.leaving(Leaving::Progress, middle(at, size), height) {
                batch.transform_from(first, &map, tint);
            }
        }
        for (index, &button) in menu.buttons().iter().enumerate() {
            let (at, size, opacity) = Self::button_area(menu, layout, index, now, alpha);
            if opacity <= 0.0 {
                continue;
            }
            let first = batch.len();
            let label = if button == MenuButton::SaveReplay {
                &self.save[menu.replay_save.index()].layout
            } else {
                &self.buttons[button as usize].layout
            };
            let sub = (button == MenuButton::Practice).then_some(&self.unavailable.layout);
            let label_height = label.height() + sub.map_or(0.0, |sub| sub.height());
            let label_at = [
                at[0] + (SIDE_PAD + ICON_SIDE + 12.0) * s,
                at[1] + (size[1] - label_height) / 2.0,
            ];
            text(
                label,
                label_at,
                at_alpha(theme.text, opacity),
                glyphs,
                batch,
            );
            if let Some(sub) = sub {
                text(
                    sub,
                    [label_at[0], label_at[1] + label.height()],
                    at_alpha(muted, opacity),
                    glyphs,
                    batch,
                );
            }
            if menu.hotkey_hints
                && let Some(hint) = self.key_hint(menu.kind, button)
            {
                text(
                    hint,
                    [
                        at[0] + size[0] - (SIDE_PAD + 5.0) * s - hint.width(),
                        at[1] + (size[1] - hint.height()) / 2.0,
                    ],
                    at_alpha(muted, opacity),
                    glyphs,
                    batch,
                );
            }
            let part = Leaving::Button(button, index);
            if let Some((map, tint)) = self.leaving(part, middle(at, size), height) {
                batch.transform_from(first, &map, tint);
            }
        }
        if menu.hotkey_hints {
            let (places, count, [left, mid]) = self.hint_line(menu.kind, layout);
            let line = &self.hints[usize::from(menu.kind == MenuKind::Fail)];
            let first = batch.len();
            for (place, (key, label)) in places[..count].iter().zip(line) {
                let key = &key.layout;
                text(
                    key,
                    [
                        left + place.plate_x + (place.plate_width - key.width()) / 2.0,
                        mid - key.height() / 2.0,
                    ],
                    at_alpha(theme.text, alpha),
                    glyphs,
                    batch,
                );
                let label = &label.layout;
                text(
                    label,
                    [left + place.label_x, mid - label.height() / 2.0],
                    at_alpha(theme.text, key_hints::LABEL_ALPHA * alpha),
                    glyphs,
                    batch,
                );
            }
            if let Some((map, tint)) = self.leaving(Leaving::Hints, [0.0; 2], height) {
                batch.transform_from(first, &map, tint);
            }
        }
        // Icons use the same atlas and batch as the labels.
        for (index, &button) in menu.buttons().iter().enumerate() {
            let (at, size, opacity) = Self::button_area(menu, layout, index, now, alpha);
            if opacity <= 0.0 {
                continue;
            }
            let colour = mix(
                button_colour(&theme, button),
                theme.text,
                selection(menu, index, now),
            );
            let first = batch.len();
            let result = push_icon(
                batch,
                glyphs,
                icon(button),
                [
                    at[0] + SIDE_PAD * s,
                    at[1] + (size[1] - ICON_SIDE * s) / 2.0,
                ],
                ICON_SIDE * s,
                at_alpha(colour, opacity),
            );
            let part = Leaving::Button(button, index);
            if let Some((map, tint)) = self.leaving(part, middle(at, size), height) {
                batch.transform_from(first, &map, tint);
            }
            stats.drawn += result.drawn;
            stats.pending += result.pending;
        }
        stats
    }
}

#[cfg(test)]
mod exit_tests {
    use super::*;

    fn view() -> SlamView {
        SlamView::new(
            Arc::new(FontRegistry::with_builtin()),
            &crate::menu_overlay::tests::labels(),
        )
    }

    #[test]
    fn the_parts_fly_their_own_ways_and_are_gone_at_the_end() {
        let mut view = view();
        let centre = [960.0, 540.0];
        let parts = [
            Leaving::Title,
            Leaving::Subtitle,
            Leaving::Chips,
            Leaving::Progress,
            Leaving::Hints,
            Leaving::Button(MenuButton::Continue, 0),
            Leaving::Button(MenuButton::Retry, 1),
            Leaving::Button(MenuButton::Quit, 2),
        ];
        for part in parts {
            assert!(view.leaving(part, centre, 1080.0).is_none(), "{part:?}");
        }
        view.set_exit(1.0);
        for part in parts {
            let (_, tint) = view.leaving(part, centre, 1080.0).unwrap();
            assert!(tint[3] < 1e-3, "{part:?} stays at {}", tint[3]);
        }
        view.set_exit(0.6);
        let at = |part| view.leaving(part, centre, 1080.0).unwrap().0.apply(centre);
        assert!(at(Leaving::Title)[1] < centre[1]);
        assert!(at(Leaving::Progress)[1] > centre[1]);
        assert!(at(Leaving::Button(MenuButton::Continue, 0))[0] < centre[0]);
        assert!(at(Leaving::Button(MenuButton::Retry, 1))[0] > centre[0]);
        // The pressed one stays where it is.
        assert_eq!(at(Leaving::Button(MenuButton::Quit, 2)), centre);
    }
}
