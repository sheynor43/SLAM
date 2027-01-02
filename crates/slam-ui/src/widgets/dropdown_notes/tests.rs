use std::sync::Arc;

use slam_text::FontRegistry;

use super::*;
use crate::widgets::{Dropdown, DropdownInput, DropdownLayout, DropdownView};

const BOUNDS: Rect = Rect {
    x: 100.0,
    y: 100.0,
    width: 400.0,
    height: 40.0,
};

/// Three options: a one-line note, a note on two lines, a name on two lines.
const LINES: NoteLines = [0x11, 0x12, 0x21, 0, 0, 0, 0, 0];

fn layout(height: f32) -> DropdownLayout {
    DropdownLayout::new(BOUNDS, 3, 1.0)
        .below(height)
        .noted(LINES)
}

fn middle(rect: Rect) -> (f32, f32) {
    (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)
}

#[test]
fn every_option_is_as_high_as_its_texts_and_hit_where_it_is_drawn() {
    // The panel's cap on a list's height does not cut a list with notes.
    let l = DropdownLayout::new(BOUNDS, 3, 1.0)
        .below(1000.0)
        .capped(50.0)
        .noted(LINES);
    assert!(l.is_noted());
    assert_eq!(l.visible(), 3);
    let options: Vec<Rect> = (0..3).map(|i| l.option(i)).collect();
    assert_eq!(options[0].height, item_height(0x11, 1.0));
    assert!(options[1].height > options[0].height);
    assert!(options[2].height > options[0].height);
    for (i, option) in options.iter().enumerate() {
        let (x, y) = middle(*option);
        assert_eq!(l.option_at(x, y), Some(i));
        // Its first and last pixel rows too.
        assert_eq!(l.option_at(x, option.y + 0.5), Some(i));
        assert_eq!(l.option_at(x, option.y + option.height - 0.5), Some(i));
    }
    for pair in options.windows(2) {
        assert_eq!(pair[0].y + pair[0].height, pair[1].y);
    }
    let list = l.list();
    let sum: f32 = options.iter().map(|o| o.height).sum();
    assert_eq!(list.height, sum + 2.0 * LIST_PAD);
    assert_eq!(list.y, BOUNDS.y + BOUNDS.height + LIST_GAP);
    assert_eq!(list.width, BOUNDS.width);
    // The padding under the last option is no option.
    assert_eq!(l.option_at(list.x + 10.0, list.y + list.height - 1.0), None);
}

#[test]
fn a_window_too_low_for_the_list_scrolls_it_and_reaches_every_option() {
    // Room for the padding rows and one option.
    let l = layout(3.0 * item_height(0x21, 1.0));
    assert_eq!(l.visible(), 1);
    let mut d = Dropdown::new(3, 0);
    d.input(DropdownInput::Activate, &l);
    for expected in 1..3 {
        d.input(DropdownInput::Down, &l);
        assert_eq!(d.highlight(), expected);
        let shown = l.scrolled(d.scroll());
        assert_eq!(shown.first(), expected);
        let (x, y) = middle(shown.option(expected));
        assert!(shown.list().contains(x, y));
        assert_eq!(shown.option_at(x, y), Some(expected));
    }
}

fn notes() -> OptionNotes {
    let item = |note: &str, value| OptionNote {
        note: note.into(),
        value,
        closed: String::new(),
    };
    OptionNotes {
        items: vec![
            item("quiet", NoteValue::Live(0)),
            item("loud", NoteValue::Live(1)),
            item("every frame", NoteValue::Text("∞".into())),
            item("any number", NoteValue::None),
        ],
        unit: " FPS".into(),
    }
}

#[test]
fn the_numbers_follow_what_they_are_given() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut view = DropdownView::new(
        Arc::clone(&registry),
        Theme::default(),
        &["Twice", "Four times", "Unlimited", "Custom"],
    )
    .with_notes(registry, &notes());
    assert_eq!(view.number(0), "", "not known yet");
    assert_eq!(view.number(2), "∞");
    view.set_live([288, 576, 1152, 0, 0, 0, 0, 0]);
    assert_eq!(view.number(0), "288 FPS");
    assert_eq!(view.number(1), "576 FPS");
    view.set_live([120, 240, 480, 0, 0, 0, 0, 0]);
    assert_eq!(view.number(0), "120 FPS");
    assert_eq!(view.number(1), "240 FPS");
    assert_eq!(view.number(3), "");
}

#[test]
fn notes_that_do_not_fit_wrap_and_make_their_option_higher() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let theme = Theme::default().settings();
    let names = ["Twice".to_owned(), "Four times".to_owned()];
    let mut notes = notes();
    notes.items.truncate(2);
    notes.items[1].note = "a note that is far too long for one line of a narrow list".into();
    let (lines, boxed) = measure(registry, &theme, &names, &notes, 300.0, 1.0);
    assert_eq!(lines[0], 0x11);
    assert!(lines[1] & 0xf > 1, "{:#x}", lines[1]);
    assert_eq!(lines[2], 0);
    assert_eq!(boxed[..2], [1, 1]);
}
