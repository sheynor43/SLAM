//! The boxes inside one row never overlap (ADR-0180), and the rows, group titles, cards and
//! section headers of the list do not either (ADR-0210).

use std::sync::Arc;

use super::*;
use crate::theme::ColourScheme;

fn spec(kind: RowKind) -> RowSpec {
    RowSpec {
        section: 0,
        kind,
        restart_required: true,
        group: 0,
    }
}

fn overlaps(a: &Rect, b: &Rect) -> bool {
    a.width > 0.0
        && a.height > 0.0
        && b.width > 0.0
        && b.height > 0.0
        && a.x < b.x + b.width - 0.01
        && b.x < a.x + a.width - 0.01
        && a.y < b.y + b.height - 0.01
        && b.y < a.y + a.height - 0.01
}

fn inside(part: &Rect, whole: &Rect) -> bool {
    part.x >= whole.x - 0.01
        && part.y >= whole.y - 0.01
        && part.x + part.width <= whole.x + whole.width + 0.01
        && part.y + part.height <= whole.y + whole.height + 0.01
}

#[test]
fn name_badge_help_and_hint_boxes_of_every_row_kind_never_overlap() {
    use slam_text::FontRegistry;
    let registry = Arc::new(FontRegistry::with_builtin());
    let kinds = [
        RowKind::Slider {
            min: 0.0,
            max: 100.0,
            step: 1.0,
            value: 5.0,
        },
        RowKind::Toggle { value: false },
        RowKind::Dropdown {
            options: 3,
            selected: 0,
        },
        RowKind::Segmented {
            options: 3,
            selected: 0,
        },
        RowKind::Key {
            value: KeyValue::Key(29),
        },
    ];
    let languages = [
        (
            "A long setting name",
            "after restart",
            "A note on the row\nand a second line",
        ),
        (
            "Очень длинное название настройки, которое не помещается ни в какую строку",
            "после перезапуска",
            "Заметка к строке\nи вторая строка",
        ),
    ];
    for kind in kinds {
        for (label, marker, hint) in languages {
            for ui_scale in [0.85, 1.0] {
                for (width, height) in [(1920.0, 1080.0), (1280.0, 720.0), (600.0, 720.0)] {
                    let theme = Theme::new(ColourScheme::default(), ui_scale);
                    let rows = [spec(kind)];
                    let labels = SettingsLabels {
                        sections: vec!["A".to_owned()],
                        groups: vec!["G".to_owned()],
                        help_mark: "?".to_owned(),
                        rows: vec![RowLabels {
                            label: label.to_owned(),
                            hint: hint.to_owned(),
                            options: vec!["A".to_owned(); 3],
                            ..RowLabels::default()
                        }],
                        restart: marker.to_owned(),
                        ..SettingsLabels::default()
                    };
                    let mut view = SettingsView::new(registry.clone(), theme, &rows, &labels);
                    view.lay_out_for(width, height);
                    let layout = SettingsLayout::new(width, height, &theme.settings());
                    // A slider's row is tight, and its long names wrap: the screen adds the
                    // measured line.
                    let slider = matches!(kind, RowKind::Slider { .. });
                    let grow = Grow {
                        tight: slider,
                        label: if slider {
                            LINE_CELLS
                        } else if matches!(kind, RowKind::Toggle { .. }) {
                            // As the application measures it: the name's second line.
                            view::measure_rows(registry.clone(), &layout, &rows, &labels)[0].label
                        } else {
                            0
                        },
                        ..Grow::default()
                    };
                    let boxes = view.row_boxes(&layout, 0, 0, true, false, grow);
                    let badge = boxes.badge.expect("a restart row has a badge box");
                    let mut parts = vec![("label", boxes.label), ("badge", badge)];
                    let toggle = matches!(kind, RowKind::Toggle { .. });
                    // A row with a hint that is not a toggle's has a help mark: the hint
                    // shows under the control only while the application says so.
                    if let Some(help) = boxes.help {
                        parts.push(("help", help));
                    }
                    assert_eq!(boxes.help.is_some(), !toggle, "{kind:?}");
                    for (i, hint) in boxes.hints.iter().enumerate() {
                        if hint.height > 0.0 {
                            parts.push(("hint", *hint));
                            assert!(i == 0 || toggle, "only a toggle has two hint lines");
                        }
                    }
                    let cells = if toggle {
                        TOGGLE_HINT_CELLS + u16::from(grow.label)
                    } else if slider {
                        SLIDER_HINT_CELLS + u16::from(LINE_CELLS)
                    } else {
                        FIELD_HINT_CELLS
                    };
                    let row = layout.row_cells(0, cells);
                    for (name, part) in &parts {
                        assert!(
                            inside(part, &boxes.inner) && inside(part, &row),
                            "{name} {part:?} leaves the row {row:?} at {width}x{height}"
                        );
                    }
                    // A name that wraps keeps its badge and help mark on its last line, beside
                    // the text and inside the name's box: they are checked against the other
                    // parts, and to stay below the lines above the last.
                    let wrapped = boxes.line_cy > boxes.label.y + boxes.label.height / 2.0 + 1.0;
                    if wrapped {
                        for part in [Some(badge), boxes.help].into_iter().flatten() {
                            assert!(
                                part.y + part.height / 2.0 >= boxes.line_cy - 1.0,
                                "{part:?} is not on the last line {}",
                                boxes.line_cy
                            );
                        }
                        parts.retain(|(name, _)| *name != "label");
                    }
                    for (i, (na, a)) in parts.iter().enumerate() {
                        for (nb, b) in &parts[i + 1..] {
                            assert!(
                                !overlaps(a, b),
                                "{na} {a:?} overlaps {nb} {b:?} ({kind:?}, {label}, {ui_scale}, {width}x{height})"
                            );
                        }
                    }
                    if toggle {
                        let track = ToggleLayout::new(boxes.inner, &theme, layout.scale).track;
                        for (_, part) in &parts {
                            assert!(
                                !overlaps(part, &track),
                                "{part:?} over the toggle {track:?}"
                            );
                        }
                    } else {
                        // The control sits under the name and clear of the hint line.
                        let control = layout.widget_g(0, grow);
                        for (name, part) in &parts {
                            assert!(!overlaps(part, &control), "{name} over the control");
                        }
                        assert!(inside(&control, &boxes.inner));
                    }
                }
            }
        }
    }
}

/// Every item of the list — section headers, group titles, cards, rows — keeps clear of the
/// others, for every kind of row, in both languages' extremes.
#[test]
fn headers_titles_cards_and_rows_of_the_list_never_overlap() {
    let kinds = [
        RowKind::Slider {
            min: 0.0,
            max: 1.0,
            step: 0.1,
            value: 0.5,
        },
        RowKind::Toggle { value: true },
        RowKind::Dropdown {
            options: 5,
            selected: 1,
        },
        RowKind::Segmented {
            options: 2,
            selected: 0,
        },
        RowKind::Key {
            value: KeyValue::Empty,
        },
        RowKind::Button,
        RowKind::Primary,
        RowKind::Hold,
        RowKind::Tile,
        RowKind::Tile,
        RowKind::Tile,
        RowKind::Note,
    ];
    let mut rows = Vec::new();
    for section in 0..2 {
        for group in 0..2_u16 {
            for kind in kinds {
                rows.push(RowSpec {
                    section,
                    kind,
                    restart_required: false,
                    group,
                });
            }
        }
    }
    for (width, height, ui_scale) in [
        (1920.0, 1080.0, 1.0),
        (1280.0, 720.0, 0.85),
        (560.0, 600.0, 1.0),
    ] {
        let theme = Theme::new(ColourScheme::default(), ui_scale);
        let layout = SettingsLayout::new(width, height, &theme);
        let mut screen = SettingsScreen::new(&rows, 2);
        screen.set_hint(1, true);
        // Every item as a rectangle: (name, rect).
        let mut items: Vec<(String, Rect)> = Vec::new();
        for section in 0..2 {
            let header = screen.header(section).expect("the section has rows");
            items.push((format!("header {section}"), layout.section_header(header)));
        }
        let snapshot = screen.snapshot();
        let mut first = None;
        #[allow(clippy::needless_range_loop)]
        for row in 0..rows.len() {
            let slot = screen.slot(row);
            let cells = screen.cells(row);
            let rect = match (snapshot.widgets[row], rows[row].kind) {
                (_, RowKind::Tile) => layout.tile(slot),
                (_, RowKind::Button | RowKind::Primary | RowKind::Hold) => layout.button(slot),
                _ => layout.inner(slot, cells),
            };
            items.push((format!("row {row}"), rect));
            let edges = snapshot.edges[row];
            if edges & EDGE_FIRST != 0 {
                first = Some(slot);
                items.push((format!("title {row}"), layout.group_title(slot)));
            }
            if edges & EDGE_LAST != 0 {
                let card = layout.card(first.take().unwrap(), slot, cells);
                // A card holds its title and rows (checked below) and ends before the next
                // item: nothing of it overlaps a header.
                for (name, rect) in items.iter().filter(|(n, _)| n.starts_with("header")) {
                    assert!(!overlaps(&card, rect), "card of row {row} over {name}");
                }
                let rows_in: Vec<_> = items
                    .iter()
                    .filter(|(n, _)| n.starts_with("row") || n.starts_with("title"))
                    .filter(|(_, r)| overlaps(&card, r))
                    .collect();
                for (name, rect) in rows_in {
                    assert!(
                        inside(rect, &card),
                        "{name} {rect:?} leaves the card {card:?}"
                    );
                }
            }
        }
        for (i, (na, a)) in items.iter().enumerate() {
            for (nb, b) in &items[i + 1..] {
                assert!(!overlaps(a, b), "{na} {a:?} overlaps {nb} {b:?}");
            }
        }
        // The list ends where the screen's lines say.
        let last = screen.lines();
        assert!(
            layout.row_cells(last, 0).y
                >= items
                    .iter()
                    .map(|(_, r)| r.y + r.height)
                    .fold(0.0, f32::max)
                    - 0.01
        );
    }
}

#[test]
fn cards_have_their_tail_and_the_gap_between_them() {
    let theme = Theme::default();
    let layout = SettingsLayout::new(1280.0, 720.0, &theme);
    let rows = [
        RowSpec {
            group: 0,
            ..spec(RowKind::Toggle { value: false })
        },
        RowSpec {
            group: 1,
            ..spec(RowKind::Toggle { value: false })
        },
    ];
    let screen = SettingsScreen::new(&rows, 1);
    let first = layout.card(screen.slot(0), screen.slot(0), screen.cells(0));
    let second = layout.card(screen.slot(1), screen.slot(1), screen.cells(1));
    let gap = second.y - (first.y + first.height);
    // The cards are one cell apart: the gap is the tail cells the card does not cover.
    let expected =
        f32::from(GROUP_TAIL_CELLS - CARD_TAIL_CELLS + GROUP_HEAD_CELLS - GROUP_HEAD_CELLS)
            * layout.cell();
    assert!((gap - expected).abs() < 0.01, "{gap} vs {expected}");
}

#[test]
fn a_slider_row_is_dense_and_nothing_in_it_overlaps() {
    let rows = [
        spec(RowKind::Slider {
            min: 0.0,
            max: 100.0,
            step: 1.0,
            value: 50.0,
        }),
        spec(RowKind::Toggle { value: false }),
    ];
    let s = SettingsScreen::new(&rows, 1);
    assert_eq!(s.cells(0), SLIDER_CELLS);
    let theme = Theme::new(ColourScheme::default(), 1.0).settings();
    let l = SettingsLayout::new(1920.0, 1080.0, &theme);
    let grow = s.grow(0);
    assert!(grow.tight);
    let row = l.row_cells(s.slot(0), SLIDER_CELLS);
    let label = l.label_g(s.slot(0), grow);
    let widget = l.widget_g(s.slot(0), grow);
    // The name, then the control a few pixels under it, the row's padding below.
    assert!(label.y + label.height <= widget.y + 0.01);
    assert!(widget.y - (label.y + label.height) <= l.cell());
    assert!(inside(&label, &row) && inside(&widget, &row));
    assert!(row.y + row.height - (widget.y + widget.height) >= 0.5 * l.cell() - 0.01);
    // The chip and the knob stay in the control's box at both ends.
    let layout = l.slider_for_test(s.slot(0), grow);
    // The name is nearer its own track than the track of the row above it.
    let own = centre_y(&layout.track) - centre_y(&label);
    let above = row.height - own;
    assert!(own * 1.3 < above, "{own} {above}");
    // The line is drawn from the name's left edge to its mirror; the knob travels inside.
    let groove = layout.groove();
    assert_eq!(groove.x, label.x);
    // At either end the round knob is on the line's own end, which it covers.
    let radius = theme.widget_knob_width / 2.0 * l.scale;
    assert!((layout.track.x - radius - groove.x).abs() < 0.01);
    let left = layout.track.x - groove.x;
    let right = groove.x + groove.width - (layout.track.x + layout.track.width);
    assert!((left - right).abs() < 0.01, "{left} {right}");
    assert!(inside(&layout.value, &widget));
    assert!(inside(&layout.track, &widget));
    // About 66 px at 1080p (cells of 8 px), as the toggles' rows are padded.
    assert!(row.height <= 68.0 * l.scale / (1080.0 / 1080.0) + 0.01 || row.height <= 70.0);
}

fn centre_y(r: &Rect) -> f32 {
    r.y + r.height / 2.0
}

#[test]
fn a_stacked_sliders_name_is_nearer_its_own_track() {
    let theme = Theme::new(ColourScheme::default(), 1.0).settings();
    let row = Rect {
        x: 40.0,
        y: 100.0,
        width: 390.0,
        height: 65.0,
    };
    let l = SettingsLayout::stacked(row, 1080.0, &theme);
    let slider = l.slider(0, Grow::default());
    let name = row.y + row.height * super::STACKED_LINE / 2.0;
    let own = centre_y(&slider.track) - name;
    let above = row.height - own;
    assert!((own - 26.3).abs() < 1.0, "{own}");
    assert!((above - 38.7).abs() < 1.0, "{above}");
    assert!(inside(&slider.value, &row) && inside(&slider.track, &row));
    assert_eq!(slider.groove().x, row.x);
}

#[test]
fn a_button_is_50_px_at_1080p() {
    let theme = Theme::new(ColourScheme::default(), 1.0).settings();
    let l = SettingsLayout::new(1920.0, 1080.0, &theme);
    assert!(
        (l.button(0).height - 50.0).abs() < 0.2,
        "{}",
        l.button(0).height
    );
}

#[test]
fn the_conflict_dialog_has_the_same_padding_on_all_sides() {
    let theme = Theme::new(ColourScheme::default(), 1.0).settings();
    let l = SettingsLayout::new(1920.0, 1080.0, &theme);
    let (frame, heading) = (l.dialog(), l.dialog_row(0));
    let apply = l.dialog_row(5);
    let pad = heading.x - frame.x;
    let near = |a: f32| assert!((a - pad).abs() < 0.01, "{a} {pad}");
    near(heading.y - frame.y);
    near(frame.x + frame.width - (heading.x + heading.width));
    near(frame.y + frame.height - (apply.y + apply.height));
}
