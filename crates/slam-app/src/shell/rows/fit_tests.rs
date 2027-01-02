use std::sync::Arc;

use slam_text::FontRegistry;
use slam_ui::settings_screen::RowKind;
use slam_ui::theme::Theme;
use slam_ui::widgets::{ButtonLayout, ButtonView, SegmentedView};

use super::*;

#[test]
fn russian_window_mode_and_slider_labels_fit_without_shrinking() {
    use slam_text::{LayoutContext, TextStyle, UI_FAMILY};
    use slam_ui::settings_screen::{LINE_CELLS, measure_rows, panel::panel_layout};

    let localizer = Localizer::builtin().unwrap();
    localizer.set_language("ru").unwrap();
    let settings = Settings::default();
    let rows = Rows::new(&settings);
    let labels = rows.labels(&localizer);
    let specs = rows.specs(&settings);
    let fonts = Arc::new(FontRegistry::with_builtin());
    let family = fonts.family(UI_FAMILY).unwrap();
    let menu = Theme::default();
    let theme = menu.settings();
    let mut ctx = LayoutContext::new();

    for (window_width, window_height) in [(1280.0, 720.0), (1920.0, 1080.0)] {
        let layout = panel_layout(window_width, window_height, &menu);
        let scale = layout.scale;
        let grow = measure_rows(Arc::clone(&fonts), &layout, &specs, &labels);
        let face = TextStyle::new(family, theme.font_weight, theme.value_text_size * scale);

        let mode = Row::ScreenMode as usize;
        let fullscreen = &labels.rows[mode].options[2];
        let segment = layout.segmented_at(0, 3).segment(2);
        let width = ctx.layout(&fonts, fullscreen, &face).width();
        assert!(
            width + theme.widget_pad * scale <= segment.width,
            "{fullscreen}"
        );

        let row = Row::PositionalHitsoundsLevel as usize;
        let off = &labels.rows[row].zero_text;
        let width = ctx.layout(&fonts, off, &face).width();
        let slider = layout.slider(0, grow[row]);
        assert!(
            width + 2.0 * slider.value_pad <= slider.value.width,
            "{off}"
        );
        assert!(slider.track.width > 0.0);

        let sensitivity = Row::Sensitivity as usize;
        assert_eq!(grow[sensitivity].hint, LINE_CELLS);
        let mut note = TextStyle::new(family, theme.font_weight, theme.note_size * scale);
        let room = layout.inner(0, slam_ui::settings_screen::FIELD_CELLS).width;
        note.max_width = Some(room - (theme.widget_toggle_width + theme.widget_pad) * scale);
        let mouse = &labels.rows[Row::HighPrecisionMouse as usize].hint;
        for paragraph in mouse.lines() {
            let wrapped = ctx.layout(&fonts, paragraph, &note);
            assert!(wrapped.lines().len() <= 2, "{paragraph}");
        }
    }
}

/// Every button, segmented control and skin action of the settings panel shows its whole
/// text, in every language and at several window sizes: a label may shrink to fit but
/// is never cut by an ellipsis.
#[test]
fn button_and_segment_labels_fit_in_all_languages() {
    let settings = Settings::default();
    let rows = Rows::new(&settings);
    let specs = rows.specs(&settings);
    let localizer = Localizer::builtin().unwrap();
    let registry = Arc::new(FontRegistry::with_builtin());
    let theme = Theme::default();
    let mut failures = Vec::new();
    let mut checked = 0;
    for source in slam_ui::i18n::BUILTIN_LANGUAGES {
        let language = source.langid;
        localizer.set_language(language).unwrap();
        let labels = rows.labels(&localizer);
        for (w, h) in [(1280.0, 720.0), (1920.0, 1080.0), (2560.0, 1440.0)] {
            let layout = slam_ui::settings_screen::panel::panel_layout(w, h, &theme);
            let grows = slam_ui::settings_screen::measure_rows(
                Arc::clone(&registry),
                &layout,
                &specs,
                &labels,
            );
            for (i, spec) in specs.iter().enumerate() {
                let row = &labels.rows[i];
                let slot = 0;
                checked += usize::from(matches!(
                    spec.kind,
                    RowKind::Button
                        | RowKind::Primary
                        | RowKind::Hold
                        | RowKind::SkinActions
                        | RowKind::Segmented { .. }
                        | RowKind::SegmentedBare { .. }
                ));
                match spec.kind {
                    RowKind::Button | RowKind::Primary | RowKind::Hold if !row.shows_value => {
                        let text = if row.button.is_empty() {
                            &row.label
                        } else {
                            &row.button
                        };
                        let view = ButtonView::new(
                            Arc::clone(&registry),
                            theme.settings(),
                            text,
                            row.icon,
                        );
                        let mut view = if row.centred {
                            view.centred(row.external)
                        } else {
                            view.left_aligned(row.external)
                        };
                        let at = ButtonLayout::new(layout.button(slot), layout.scale);
                        if !view.fit(&at) {
                            failures.push(format!("{language} {w}: button {text:?}"));
                        }
                    }
                    RowKind::SkinActions => {
                        let rects = layout.skin_buttons_g(slot, grows[i]);
                        for (k, text) in row.options.iter().enumerate() {
                            let mut view = ButtonView::new(
                                Arc::clone(&registry),
                                theme.settings(),
                                text,
                                Some(slam_ui::widgets::ButtonIcon::Msdf(
                                    slam_ui::settings_screen::icons::Icon::Pen,
                                )),
                            )
                            .with_wrap();
                            view.fit(&ButtonLayout::new(rects[k], layout.scale));
                            if view.label_height() > rects[k].height {
                                failures.push(format!(
                                    "{language} {w}: skin action {text:?} needs more height"
                                ));
                            }
                        }
                    }
                    RowKind::Segmented { .. } | RowKind::SegmentedBare { .. } => {
                        let mut view = SegmentedView::new(
                            Arc::clone(&registry),
                            theme.settings(),
                            &row.options,
                        );
                        let at = if matches!(spec.kind, RowKind::SegmentedBare { .. }) {
                            layout.segmented_bare(slot, row.options.len())
                        } else {
                            layout.segmented_at(slot, row.options.len())
                        };
                        if !view.fit(&at) {
                            failures.push(format!("{language} {w}: segments {:?}", row.options));
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    assert!(checked > 50, "the test looked at {checked} rows");
    assert!(failures.is_empty(), "cut labels: {failures:#?}");
}
