use super::*;
use crate::settings_screen::{RowKind, widget_of};

const W: f32 = 1280.0;
const H: f32 = 720.0;

fn theme() -> Theme {
    Theme {
        pinned_style: PinnedStyle::Icons,
        ..Theme::default()
    }
}

fn layout(pins: usize) -> ToolbarLayout {
    ToolbarLayout::new(W, H, &theme(), pins)
}

fn toggle() -> RowWidget {
    widget_of(RowKind::Toggle { value: false })
}

fn centre(rect: &Rect) -> [f32; 2] {
    rect.centre()
}

fn with_pins(rows: &[u16]) -> Toolbar {
    let mut bar = Toolbar::new();
    bar.set_pins(rows);
    bar
}

#[test]
fn the_buttons_are_on_the_left_and_the_pins_before_the_clock() {
    let layout = layout(3);
    assert_eq!(layout.settings.x, 0.0);
    assert!(layout.home.x >= layout.settings.x + layout.settings.width);
    let pins = layout.pins();
    assert_eq!(pins.len(), 3);
    assert!(pins[0].x < pins[1].x && pins[1].x < pins[2].x);
    assert!(pins[2].x + pins[2].width <= layout.clock.x + 0.01);
    assert!(pins[0].x > layout.home.x + layout.home.width);
    assert_eq!(layout.bar.width, W);
    assert!(layout.height() > 0.0);
}

#[test]
fn the_height_follows_the_theme_scale() {
    let big = ToolbarLayout::new(W, H, &theme().with_ui_scale(1.25), 0);
    assert!(big.height() > layout(0).height() * 1.2);
}

#[test]
fn targets_are_found_by_point() {
    let layout = layout(2);
    let [x, y] = centre(&layout.settings);
    assert_eq!(layout.target_at(x, y), Some(Target::Settings));
    let [x, y] = centre(&layout.home);
    assert_eq!(layout.target_at(x, y), Some(Target::Home));
    let [x, y] = centre(&layout.pins()[1]);
    assert_eq!(layout.target_at(x, y), Some(Target::Pin(1)));
    assert_eq!(layout.target_at(W / 2.0, layout.height() / 2.0), None);
}

#[test]
fn the_popup_is_under_its_pin_and_within_the_window() {
    let layout = layout(8);
    for pin in 0..8 {
        let popup = layout.popup(pin);
        assert!(popup.y >= layout.height());
        assert!(popup.x >= 0.0 && popup.x + popup.width <= W + 0.01);
    }
    // Pins at the far left still keep the popup in the window.
    let narrow = ToolbarLayout::new(300.0, H, &theme(), 8);
    for pin in 0..8 {
        let popup = narrow.popup(pin);
        assert!(popup.x >= 0.0);
    }
}

#[test]
fn buttons_ask_for_their_action() {
    let layout = layout(1);
    let mut bar = with_pins(&[5]);
    let [x, y] = centre(&layout.settings);
    assert_eq!(bar.press(x, y, &layout), Some(ToolbarEvent::OpenSettings));
    let [x, y] = centre(&layout.home);
    assert_eq!(bar.press(x, y, &layout), Some(ToolbarEvent::Home));
    let [x, y] = centre(&layout.pins()[0]);
    assert_eq!(
        bar.press(x, y, &layout),
        Some(ToolbarEvent::OpenPopup { pin: 0 })
    );
}

#[test]
fn the_bar_takes_presses_on_it_but_not_below() {
    let layout = layout(0);
    let mut bar = Toolbar::new();
    assert_eq!(
        bar.press(W / 2.0, layout.height() / 2.0, &layout),
        Some(ToolbarEvent::Absorbed)
    );
    assert_eq!(bar.press(W / 2.0, layout.height() + 5.0, &layout), None);
}

#[test]
fn floating_controls_and_popups_follow_the_inset_bar() {
    let theme = Theme {
        toolbar_style: ToolbarStyle::Floating,
        ..theme()
    };
    let layout = ToolbarLayout::new(W, H, &theme, 2);
    assert!(layout.bar.x > 0.0 && layout.bar.y > 0.0);
    let [x, y] = layout.notifications.centre();
    assert_eq!(layout.target_at(x, y), Some(Target::Notifications));
    assert_eq!(
        Toolbar::new().press(x, y, &layout),
        Some(ToolbarEvent::OpenNotifications)
    );
    assert_eq!(layout.target_at(x, layout.bar.y / 2.0), None);
    assert!(layout.popup(1).y > layout.height());
}

#[test]
fn floating_margins_and_height_have_separate_roles() {
    let theme = Theme {
        toolbar_style: ToolbarStyle::Floating,
        toolbar_height: 68.0,
        toolbar_floating_margins: [25.0, 40.0, 32.0, 8.0],
        ..theme()
    };
    let layout = ToolbarLayout::new(W, H, &theme, 2);
    let scale = theme.scale(H);
    assert_eq!(layout.bar.x, 8.0 * scale);
    assert_eq!(layout.bar.y, 25.0 * scale);
    assert_eq!(layout.bar.width, W - 48.0 * scale);
    assert_eq!(layout.bar.height, 68.0 * scale);
    assert_eq!(theme.toolbar_extent(), 125.0);
    assert!(layout.popup(0).y < theme.toolbar_extent() * scale);
    assert_eq!(
        layout.target_at(4.0 * scale, layout.settings.centre()[1]),
        None
    );

    let narrow = ToolbarLayout::new(280.0, H, &theme, MAX_PINS);
    let controls = [
        narrow.settings,
        narrow.home,
        narrow.player,
        narrow.clock,
        narrow.notifications,
    ];
    assert!(
        controls
            .windows(2)
            .all(|c| c[0].x + c[0].width <= c[1].x + 0.01)
    );
    assert!(narrow.pin_menu.is_some());

    let solid = Theme {
        toolbar_style: ToolbarStyle::Solid,
        ..theme
    };
    let layout = ToolbarLayout::new(W, H, &solid, 2);
    assert_eq!(
        (layout.bar.x, layout.bar.y, layout.bar.width),
        (0.0, 0.0, W)
    );
    assert_eq!(solid.toolbar_extent(), solid.toolbar_height);
}

#[test]
fn glass_shadow_fades_and_grows_only_after_hover() {
    use slam_render::{Extent, Origin, atlas::UvRect, textures::TextureId};

    let theme = Theme {
        toolbar_style: ToolbarStyle::Glass,
        ..theme()
    };
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut view = ToolbarView::new(registry, theme, &ToolbarLabels::default());
    let layout = ToolbarLayout::new(W, H, &theme, 0);
    let white = AtlasRegion {
        texture: TextureId(0),
        uv: UvRect::FULL,
        size: Extent::new(1, 1),
        origin: Origin::new(0, 0),
    };
    let mut batch = ShapeBatch::with_capacity(2);
    let idle = ToolbarFrame::default();
    let hovered = ToolbarFrame {
        bar_hover: true,
        ..idle
    };
    let duration = Theme::ns(theme.control_slide_ms);
    view.push_fill(&mut batch, &layout, &idle, 0, white);
    assert_eq!(batch.len(), 2);
    batch.clear();
    view.push_fill(&mut batch, &layout, &hovered, 0, white);
    assert_eq!(batch.len(), 2);
    batch.clear();
    view.push_fill(&mut batch, &layout, &hovered, duration / 2, white);
    assert_eq!(batch.len(), 3);
    let mid = batch.vertices()[0];
    batch.clear();
    view.push_fill(&mut batch, &layout, &hovered, duration, white);
    let full = batch.vertices()[0];
    assert!(mid.colour[3] < full.colour[3]);
    assert!(mid.params[1].abs() < full.params[1].abs());
    batch.clear();
    let softer = ToolbarFrame {
        shadow_strength: 0.3,
        ..hovered
    };
    view.push_fill(&mut batch, &layout, &softer, duration, white);
    assert!(batch.vertices()[0].colour[3] < full.colour[3]);
    batch.clear();
    view.push_fill(&mut batch, &layout, &idle, duration, white);
    assert_eq!(batch.len(), 3);
    batch.clear();
    view.push_fill(&mut batch, &layout, &idle, duration * 2, white);
    assert_eq!(batch.len(), 2);

    view.theme = theme.with_animations(Animations::Off, 1.0);
    batch.clear();
    view.push_fill(&mut batch, &layout, &hovered, duration * 2, white);
    assert_eq!(batch.len(), 3);
    view.theme.shadow = 0.0;
    batch.clear();
    view.push_fill(&mut batch, &layout, &hovered, duration * 2, white);
    assert_eq!(batch.len(), 2);
}

#[test]
fn the_tooltip_fades_in_and_out_and_switches_to_the_new_target() {
    let mut tip = TipMotion::default();
    let settings = Some(Target::Settings);
    assert_eq!(tip.update(settings, 0, 100), None);
    let (target, alpha) = tip.update(settings, 50, 100).unwrap();
    assert_eq!(target, Target::Settings);
    assert!(alpha > 0.0 && alpha < 1.0);
    assert_eq!(
        tip.update(settings, 100, 100),
        Some((Target::Settings, 1.0))
    );
    assert_eq!(tip.update(None, 100, 100), Some((Target::Settings, 1.0)));
    let (target, alpha) = tip.update(None, 150, 100).unwrap();
    assert_eq!(target, Target::Settings);
    assert!(alpha > 0.0 && alpha < 1.0);
    assert_eq!(tip.update(None, 200, 100), None);
    assert_eq!(
        tip.update(Some(Target::Home), 201, 0),
        Some((Target::Home, 1.0))
    );
    assert_eq!(tip.update(None, 202, 0), None);
}

#[test]
fn chips_use_their_full_width_and_overflow_pins_use_one_menu() {
    let theme = Theme {
        pinned_style: PinnedStyle::Chips,
        ..theme()
    };
    let layout = ToolbarLayout::new(W, H, &theme, MAX_PINS);
    assert_eq!(layout.pins().len(), MAX_PINS);
    for (i, chip) in layout.pins().iter().enumerate() {
        assert!(chip.width > chip.height);
        assert_eq!(
            layout.target_at(chip.x + chip.width - 1.0, chip.y + 1.0),
            Some(Target::Pin(i))
        );
    }
    let layout = ToolbarLayout::new(480.0, H, &theme, MAX_PINS);
    assert!(layout.pins().is_empty());
    let [x, y] = layout.pin_menu.unwrap().centre();
    assert_eq!(
        Toolbar::new().press(x, y, &layout),
        Some(ToolbarEvent::OpenPinMenu)
    );
}

#[test]
fn the_pin_menu_routes_each_control_and_closes_with_escape() {
    let theme = Theme {
        pinned_style: PinnedStyle::Menu,
        ..theme()
    };
    let layout = ToolbarLayout::new(W, H, &theme, 2);
    let mut bar = with_pins(&[41, 52]);
    let mut widgets = [None; MAX_PINS];
    widgets[..2].fill(Some(toggle()));
    bar.show_pin_menu(widgets, 17);
    let toggle = crate::widgets::ToggleLayout::new(layout.row(1, 0.0).row(0), &theme, layout.scale);
    let [x, y] = toggle.track.centre();
    assert_eq!(
        bar.press(x, y, &layout),
        Some(ToolbarEvent::Changed {
            row: 52,
            value: RowValue::Toggle(true)
        })
    );
    let frame = bar.frame(true, 0);
    assert_eq!(frame.pin_menu_since_ns, Some(17));
    assert!(matches!(frame.pin_widgets[0], Some(RowWidget::Toggle(t)) if !t.value()));
    assert!(matches!(frame.pin_widgets[1], Some(RowWidget::Toggle(t)) if t.value()));
    assert_eq!(bar.back(&layout), Some(ToolbarEvent::ClosePopup));
    assert!(!bar.popup_open());
}

#[test]
fn inline_sliders_are_visible_without_hover_and_take_the_first_press() {
    let theme = Theme {
        pinned_style: PinnedStyle::Slider,
        ..theme()
    };
    let sliders = [true, false, true, false, false, false, false, false];
    let layout = ToolbarLayout::with_sliders(W, H, &theme, 3, sliders);
    assert!(layout.pins()[0].width > layout.player.width);
    assert_eq!(layout.pins()[1].width, layout.player.width);
    assert!(layout.pins()[2].width > layout.player.width);
    let mut bar = with_pins(&[5, 6, 7]);
    bar.set_slider_pins(sliders);
    let track = layout.inline_slider(0).unwrap().track;
    let [x, y] = track.centre();
    assert_eq!(
        bar.press(x, y, &layout),
        Some(ToolbarEvent::OpenInline { pin: 0, x, y })
    );
    bar.show_popup(
        0,
        RowWidget::Slider(crate::widgets::Slider::new(0.0, 100.0, 1.0, 0.0)),
        0,
    );
    assert_eq!(
        bar.press(x, y, &layout),
        Some(ToolbarEvent::Changed {
            row: 5,
            value: RowValue::Slider(50.0)
        })
    );
    bar.release(&layout);
    assert_eq!(
        bar.pointer(0.0, H / 2.0, &layout),
        Some(ToolbarEvent::ClosePopup)
    );
    assert_eq!(bar.frame(true, 0).slider_pins, sliders);
}

#[test]
fn a_popup_reverses_its_motion_when_reopened_mid_close() {
    let mut motion = PinMotion::default();
    let layout = layout(2);
    let frame = ToolbarFrame::default();
    let theme = Theme::default();
    let surface = PinSurface::Card(3);
    let sample = |motion: &mut PinMotion, next, ms: u64| {
        motion.update(next, layout, &frame, ms * 1_000_000, &theme)
    };
    assert_eq!(sample(&mut motion, Some(surface), 0), 0.0);
    for ms in (8..=296).step_by(8) {
        sample(&mut motion, Some(surface), ms);
    }
    assert_eq!(sample(&mut motion, Some(surface), 304), 1.0);
    // Closing is not at once: the popup is still drawn on its way out.
    let closing = sample(&mut motion, None, 344);
    assert!(closing > 0.0 && closing < 1.0, "{closing}");
    assert!(motion.frame.is_some());
    let back = sample(&mut motion, Some(surface), 352);
    assert!(back > 0.0, "{back}");
    sample(&mut motion, None, 360);
    for ms in (368..=800).step_by(8) {
        sample(&mut motion, None, ms);
    }
    assert_eq!(sample(&mut motion, None, 808), 0.0);
    assert!(motion.frame.is_none());
}

#[test]
fn a_click_outside_closes_the_popup_and_takes_the_click() {
    let layout = layout(2);
    let mut bar = with_pins(&[1, 2]);
    bar.show_popup(0, toggle(), 0);
    assert!(bar.popup_open());
    assert_eq!(
        bar.press(5.0, 600.0, &layout),
        Some(ToolbarEvent::ClosePopup)
    );
    assert!(!bar.popup_open());
}

#[test]
fn clicking_the_pin_of_the_open_popup_closes_it_and_another_pin_switches() {
    let layout = layout(2);
    let mut bar = with_pins(&[1, 2]);
    bar.show_popup(0, toggle(), 0);
    let [x, y] = centre(&layout.pins()[0]);
    assert_eq!(bar.press(x, y, &layout), Some(ToolbarEvent::ClosePopup));
    bar.show_popup(0, toggle(), 0);
    let [x, y] = centre(&layout.pins()[1]);
    assert_eq!(
        bar.press(x, y, &layout),
        Some(ToolbarEvent::OpenPopup { pin: 1 })
    );
    assert!(!bar.popup_open(), "the application opens the next one");
}

#[test]
fn escape_closes_the_popup() {
    let layout = layout(1);
    let mut bar = with_pins(&[1]);
    assert_eq!(bar.back(&layout), None);
    bar.show_popup(0, toggle(), 0);
    assert_eq!(bar.back(&layout), Some(ToolbarEvent::ClosePopup));
    assert!(!bar.popup_open());
}

#[test]
fn a_press_on_the_popups_toggle_changes_the_value() {
    let layout = layout(1);
    let mut bar = with_pins(&[7]);
    bar.show_popup(0, toggle(), 0);
    let row = layout.row(0, 0.0).row(0);
    let [x, y] = centre(&row);
    assert_eq!(
        bar.press(x, y, &layout),
        Some(ToolbarEvent::Changed {
            row: 7,
            value: RowValue::Toggle(true)
        })
    );
    assert!(bar.popup_open(), "a change keeps the popup");
}

#[test]
fn a_slider_in_the_popup_follows_a_drag() {
    let layout = layout(1);
    let mut bar = with_pins(&[3]);
    let slider = widget_of(RowKind::Slider {
        min: 0.0,
        max: 100.0,
        step: 1.0,
        value: 0.0,
    });
    bar.show_popup(0, slider, 0);
    let widget = layout.row(0, 0.0).widget(0);
    let (x, y) = (
        widget.x + widget.width * 0.1,
        widget.y + widget.height / 2.0,
    );
    let Some(ToolbarEvent::Changed {
        row: 3,
        value: RowValue::Slider(first),
    }) = bar.press(x, y, &layout)
    else {
        panic!("the press moves the slider");
    };
    let Some(ToolbarEvent::Changed {
        value: RowValue::Slider(second),
        ..
    }) = bar.pointer(x + 60.0, y, &layout)
    else {
        panic!("the drag moves it on");
    };
    assert!(second > first);
    bar.release(&layout);
    assert_eq!(bar.pointer(x + 120.0, y, &layout), None, "released");
}

#[test]
fn a_dropdown_opens_picks_and_its_list_counts_as_the_popup() {
    let layout = layout(1);
    let mut bar = with_pins(&[2]);
    let dropdown = widget_of(RowKind::Dropdown {
        options: 4,
        selected: 0,
    });
    bar.show_popup(0, dropdown, 0);
    let row = layout.row(0, 0.0);
    let [x, y] = centre(&row.widget(0));
    assert_eq!(bar.press(x, y, &layout), Some(ToolbarEvent::Absorbed));
    let list = row.dropdown_at(0, 4);
    let option = list.option(2);
    let [ox, oy] = centre(&option);
    // The option may lie outside the popup's plate: still the popup's.
    assert_eq!(
        bar.press(ox, oy, &layout),
        Some(ToolbarEvent::Changed {
            row: 2,
            value: RowValue::Choice(2)
        })
    );
    assert!(bar.popup_open());
}

#[test]
fn escape_closes_an_open_list_before_the_popup() {
    let layout = layout(1);
    let mut bar = with_pins(&[2]);
    bar.show_popup(
        0,
        widget_of(RowKind::Dropdown {
            options: 3,
            selected: 0,
        }),
        0,
    );
    let [x, y] = centre(&layout.row(0, 0.0).widget(0));
    bar.press(x, y, &layout);
    assert_eq!(bar.back(&layout), Some(ToolbarEvent::Absorbed));
    assert!(bar.popup_open());
    assert_eq!(bar.back(&layout), Some(ToolbarEvent::ClosePopup));
}

#[test]
fn setting_other_pins_closes_a_stale_popup_only() {
    let mut bar = with_pins(&[1, 2]);
    bar.show_popup(1, toggle(), 0);
    assert!(!bar.set_pins(&[1, 2, 3]));
    assert!(bar.popup_open());
    assert!(bar.set_pins(&[1, 9]));
    assert!(!bar.popup_open());
}

#[test]
fn no_more_than_the_most_pins_are_kept() {
    let rows: Vec<u16> = (0..20).collect();
    let bar = with_pins(&rows);
    assert_eq!(bar.pins().len(), MAX_PINS);
    assert_eq!(layout(20).pins().len(), MAX_PINS);
}

#[test]
fn the_frame_carries_the_state() {
    let mut bar = with_pins(&[4, 6]);
    let layout = layout(2);
    let [x, y] = centre(&layout.pins()[1]);
    bar.pointer(x, y, &layout);
    let frame = bar.frame(true, 125);
    assert!(frame.visible);
    assert_eq!(frame.hover, Some(Target::Pin(1)));
    assert_eq!(&frame.pins[..2], &[4, 6]);
    assert_eq!(frame.pin_count, 2);
    assert_eq!(frame.clock, 125);
    assert_eq!(ToolbarFrame::default().clock, NO_CLOCK);
}

fn slider_popup() -> (Toolbar, ToolbarLayout) {
    let layout = layout(1);
    let mut bar = with_pins(&[3]);
    let slider = widget_of(RowKind::Slider {
        min: 0.0,
        max: 100.0,
        step: 1.0,
        value: 10.0,
    });
    bar.show_popup(0, slider, 0);
    (bar, layout)
}

fn type_into(bar: &mut Toolbar, layout: &ToolbarLayout, text: &str) {
    for c in text.chars() {
        bar.key(SettingsInput::Type(c), layout);
    }
}

#[test]
fn a_click_on_the_value_types_it_and_enter_commits() {
    let (mut bar, layout) = slider_popup();
    // The value text is at the right end of the widget.
    let widget = layout.row(0, 0.0).widget(0);
    let [x, y] = [
        widget.x + widget.width - 10.0,
        widget.y + widget.height / 2.0,
    ];
    assert_eq!(bar.press(x, y, &layout), Some(ToolbarEvent::Absorbed));
    assert!(bar.is_editing());
    type_into(&mut bar, &layout, "64.6");
    assert_eq!(
        bar.key(SettingsInput::Activate, &layout),
        Some(ToolbarEvent::Changed {
            row: 3,
            value: RowValue::Slider(65.0)
        })
    );
    assert!(!bar.is_editing());
    assert!(bar.popup_open());
}

#[test]
fn enter_starts_typing_but_text_keys_are_not_taken_otherwise() {
    let (mut bar, layout) = slider_popup();
    assert_eq!(bar.key(SettingsInput::Type('5'), &layout), None);
    assert_eq!(bar.key(SettingsInput::Erase, &layout), None);
    assert_eq!(
        bar.key(SettingsInput::Activate, &layout),
        Some(ToolbarEvent::Absorbed)
    );
    assert!(bar.is_editing());
    type_into(&mut bar, &layout, "9");
    assert_eq!(
        bar.key(SettingsInput::Erase, &layout),
        Some(ToolbarEvent::Absorbed)
    );
    // A toggle's popup takes no Enter.
    let mut bar = with_pins(&[1]);
    bar.show_popup(0, toggle(), 0);
    assert_eq!(bar.key(SettingsInput::Activate, &layout), None);
}

#[test]
fn escape_drops_the_typed_value_before_it_closes_the_popup() {
    let (mut bar, layout) = slider_popup();
    bar.key(SettingsInput::Activate, &layout);
    type_into(&mut bar, &layout, "99");
    assert_eq!(bar.back(&layout), Some(ToolbarEvent::Absorbed));
    assert!(bar.popup_open() && !bar.is_editing());
    let Some(RowWidget::Slider(slider)) = bar.popup_widget_mut() else {
        panic!("a slider");
    };
    assert_eq!(slider.value(), 10.0);
    assert_eq!(bar.back(&layout), Some(ToolbarEvent::ClosePopup));
}

#[test]
fn a_click_outside_commits_the_typed_value_instead_of_closing() {
    let (mut bar, layout) = slider_popup();
    bar.key(SettingsInput::Activate, &layout);
    type_into(&mut bar, &layout, "30");
    assert_eq!(
        bar.press(5.0, 600.0, &layout),
        Some(ToolbarEvent::Changed {
            row: 3,
            value: RowValue::Slider(30.0)
        })
    );
    assert!(bar.popup_open());
    // The next click outside closes as before.
    assert_eq!(
        bar.press(5.0, 600.0, &layout),
        Some(ToolbarEvent::ClosePopup)
    );
}

#[test]
fn the_fade_fill_runs_on_below_the_bar_to_nothing_and_casts_no_shadow() {
    use slam_render::{Extent, Origin, atlas::UvRect, textures::TextureId};

    let theme = Theme {
        toolbar_style: ToolbarStyle::Fade,
        toolbar_fade_length: 1.5,
        ..theme()
    };
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut view = ToolbarView::new(registry, theme, &ToolbarLabels::default());
    let layout = ToolbarLayout::new(W, H, &theme, 0);
    let white = AtlasRegion {
        texture: TextureId(0),
        uv: UvRect::FULL,
        size: Extent::new(1, 1),
        origin: Origin::new(0, 0),
    };
    let mut batch = ShapeBatch::with_capacity(4);
    let idle = ToolbarFrame::default();
    let hovered = ToolbarFrame {
        bar_hover: true,
        ..idle
    };
    let duration = Theme::ns(theme.control_slide_ms);
    view.push_fill(&mut batch, &layout, &idle, 0, white);
    // The bar and its tail: no shadow at rest, and none once the pointer is on the bar.
    assert_eq!(batch.len(), 2);
    let tail = &batch.vertices()[batch.vertices().len() - 4..];
    assert!(tail.iter().any(|v| v.colour[3] <= 0.0), "ends transparent");
    assert!(
        tail.iter().any(|v| v.colour[3] > 0.0),
        "starts on the bar's end"
    );
    batch.clear();
    view.push_fill(&mut batch, &layout, &hovered, 0, white);
    view.push_fill(&mut batch, &layout, &hovered, duration, white);
    assert_eq!(batch.len(), 4, "two fills, no shadow in either");
    // The tail reaches 1.5 bar heights below the bar's end.
    let bottom = batch
        .vertices()
        .iter()
        .map(|v| v.position[1])
        .fold(f32::MIN, f32::max);
    assert!(
        (bottom - (layout.bar.y + layout.bar.height * 2.5)).abs() < 2.0,
        "{bottom}"
    );
}

#[test]
fn the_fade_tail_is_only_for_fade_and_follows_the_setting() {
    use slam_render::{Extent, Origin, atlas::UvRect, textures::TextureId};

    let test_white = || AtlasRegion {
        texture: TextureId(0),
        uv: UvRect::FULL,
        size: Extent::new(1, 1),
        origin: Origin::new(0, 0),
    };
    let registry = Arc::new(FontRegistry::with_builtin());
    for (style, length, shapes) in [
        (ToolbarStyle::Fade, 0.0, 1),
        (ToolbarStyle::Fade, 2.0, 2),
        (ToolbarStyle::Solid, 2.0, 2),
    ] {
        let theme = Theme {
            toolbar_style: style,
            toolbar_fade_length: length,
            ..theme()
        };
        let mut view = ToolbarView::new(Arc::clone(&registry), theme, &ToolbarLabels::default());
        let layout = ToolbarLayout::new(W, H, &theme, 0);
        let mut batch = ShapeBatch::with_capacity(4);
        view.push_fill(
            &mut batch,
            &layout,
            &ToolbarFrame::default(),
            0,
            test_white(),
        );
        let expected = if style == ToolbarStyle::Fade {
            shapes
        } else {
            // The solid bar draws its shadow and its fill, and no tail.
            2
        };
        assert_eq!(batch.len(), expected, "{style:?} {length}");
    }
}

#[test]
fn moving_fixed_items_across_the_split_keeps_hit_testing_and_fits_narrow_bars() {
    let mut order = ToolbarOrder::new([], 2);
    assert!(order.move_item(Target::Clock, Slot::Item(Target::Settings), false));
    assert!(order.move_item(Target::Home, Slot::Item(Target::PinMenu), false));
    let narrow = ToolbarLayout::with_order(
        220.0,
        H,
        &Theme {
            pinned_style: PinnedStyle::Menu,
            ..theme()
        },
        2,
        [false; MAX_PINS],
        DEFAULT_PIN_MENU_LABEL_WIDTH,
        &order,
    );
    assert!(narrow.clock.x < narrow.settings.x);
    assert!(narrow.settings.x + narrow.settings.width <= narrow.home.x + 0.01);
    let [x, y] = narrow.clock.centre();
    assert_eq!(narrow.drag_target(x, y), Some(Target::Clock));
    assert!(narrow.pin_menu.unwrap().x > narrow.home.x);
}

#[test]
fn the_menu_scrolls_to_pins_offscreen_without_squeezing_controls() {
    let theme = Theme {
        pinned_style: PinnedStyle::Menu,
        toolbar_height: 555.0,
        ..theme()
    };
    let layout = ToolbarLayout::new(W, H, &theme, MAX_PINS);
    assert!(layout.menu_visible() < MAX_PINS);
    let mut bar = with_pins(&[10, 11, 12, 13, 14, 15, 16, 17]);
    bar.show_pin_menu([Some(toggle()); MAX_PINS], 0);
    let [x, y] = layout.popup(0).centre();
    assert!(bar.scroll(MAX_PINS as f32, x, y, &layout));
    let layout = layout.with_menu_first(bar.pin_menu_first());
    let last = layout.menu_pins().last().unwrap();
    assert_eq!(last, MAX_PINS - 1);
    let row = layout.row(last, 0.0).row(0);
    let [x, y] = crate::widgets::ToggleLayout::new(row, &theme, layout.scale)
        .track
        .centre();
    assert_eq!(
        bar.press(x, y, &layout),
        Some(ToolbarEvent::Changed {
            row: 17,
            value: RowValue::Toggle(true)
        })
    );
}

#[test]
fn the_anchored_card_has_a_heading_and_closes_from_its_anchor() {
    let layout = layout(1);
    let controls = layout.row(0, 0.0);
    assert!(
        layout.popup(0).y + layout.popup_pad() + layout.popup_header_height() <= controls.row(0).y
    );
    assert_eq!(controls.label(0).width, 0.0);
    assert_eq!(controls.widget(0), controls.row(0));
    let mut bar = with_pins(&[9]);
    bar.show_popup(0, toggle(), 0);
    let [x, y] = layout.pins()[0].centre();
    assert_eq!(bar.press(x, y, &layout), Some(ToolbarEvent::ClosePopup));
}

#[test]
fn the_1080p_pins_scale_the_approved_preview_dimensions() {
    let layout = ToolbarLayout::new(1920.0, 1080.0, &theme(), 1);
    let design = layout.design_scale();
    let ratio = 1080.0 * 0.9 / 768.0;
    assert!((layout.popup(0).width - 340.0 * ratio).abs() < 0.01);
    assert!((pin_plate(layout.pins()[0], design).height - 34.0 * ratio).abs() < 0.01);
    let row = layout.row(0, 0.0);
    let metrics = pin_theme(&theme());
    let slider = SliderLayout::new(row.widget(0), &metrics, row.scale);
    assert!((slider.track.height - 5.0 * ratio).abs() < 0.01);
    assert!((slider.value.width - 55.0 * ratio).abs() < 0.01);

    let menu = ToolbarLayout::new(
        1920.0,
        1080.0,
        &Theme {
            pinned_style: PinnedStyle::Menu,
            ..theme()
        },
        2,
    );
    assert!((menu.popup(0).width - 390.0 * ratio).abs() < 0.01);
    let menu_width = menu.player.width * menu.theme.toolbar_icon_share
        + (DEFAULT_PIN_MENU_LABEL_WIDTH + 22.0) * ratio;
    assert!((menu.pin_menu.unwrap().width - menu_width).abs() < 0.01);
}

#[test]
fn chip_widths_follow_content_with_a_limit_and_scale_with_bar_height() {
    let theme = Theme {
        pinned_style: PinnedStyle::Chips,
        ..theme()
    };
    let mut widths = [30.0; MAX_PINS];
    widths[1] = 1000.0;
    let layout = |theme: &Theme| {
        ToolbarLayout::with_pin_widths(
            W,
            H,
            theme,
            2,
            [false; MAX_PINS],
            DEFAULT_PIN_MENU_LABEL_WIDTH,
            widths,
            &ToolbarOrder::new([], 2),
        )
    };
    let default = layout(&theme);
    let [short, long] = default.pins() else {
        panic!("both chips must fit")
    };
    assert!(short.width < long.width);
    assert!(long.width <= 2.0 * (default.player.width + 76.0 * default.bar_scale()));
    let compact = layout(&Theme {
        toolbar_height: 28.0,
        ..theme
    });
    assert!(compact.pins()[0].width < short.width);
    assert!(compact.pins()[1].width < long.width);
    let wider = layout(&Theme {
        toolbar_chip_width: 1.4,
        ..theme
    });
    assert!(wider.pins()[0].width > short.width);
    assert_eq!(wider.pins()[1].width, long.width);
}

#[test]
fn popup_width_and_height_controls_resize_their_own_axes() {
    let theme = theme();
    let default = ToolbarLayout::new(W, H, &theme, 1);
    let wide = ToolbarLayout::new(
        W,
        H,
        &Theme {
            toolbar_popup_width: 1.25,
            ..theme
        },
        1,
    );
    let tall = ToolbarLayout::new(
        W,
        H,
        &Theme {
            toolbar_popup_height: 1.25,
            ..theme
        },
        1,
    );
    assert_eq!(wide.popup(0).height, default.popup(0).height);
    assert_eq!(wide.popup(0).width, default.popup(0).width * 1.25);
    assert_eq!(tall.popup(0).width, default.popup(0).width);
    assert!((tall.popup(0).height - default.popup(0).height * 1.25).abs() < 0.01);
    assert_eq!(tall.pins(), default.pins());
}

#[test]
fn a_panel_over_the_bar_takes_its_shadow_and_the_fade_tail_away() {
    use slam_render::{Extent, Origin, atlas::UvRect, textures::TextureId};

    let white = AtlasRegion {
        texture: TextureId(0),
        uv: UvRect::FULL,
        size: Extent::new(1, 1),
        origin: Origin::new(0, 0),
    };
    let registry = Arc::new(FontRegistry::with_builtin());
    for style in [ToolbarStyle::Fade, ToolbarStyle::Solid] {
        let theme = Theme {
            toolbar_style: style,
            toolbar_fade_length: 1.5,
            ..theme()
        };
        let mut view = ToolbarView::new(Arc::clone(&registry), theme, &ToolbarLabels::default());
        let layout = ToolbarLayout::new(W, H, &theme, 0);
        let mut count = |cover: f32| {
            let mut batch = ShapeBatch::with_capacity(4);
            let frame = ToolbarFrame {
                cover,
                ..ToolbarFrame::default()
            };
            view.push_fill(&mut batch, &layout, &frame, 0, white);
            batch.len()
        };
        let open = count(0.0);
        let covered = count(1.0);
        assert!(covered <= open, "{style:?}");
        if style == ToolbarStyle::Fade {
            assert_eq!((open, covered), (2, 1), "the tail goes with the cover");
        }
    }
}

#[test]
fn after_a_followed_transition_the_bar_slides_the_rest_of_the_way() {
    let theme = Theme::default();
    let ms = |ms: f32| (f64::from(ms) * 1e6) as u64;
    let mut slide = Slide::default();
    slide.update(true, 0, &theme);
    assert_eq!(slide.update(true, ms(theme.toolbar_slide_ms), &theme), 1.0);
    // A transition into a screen without the bar drives it part of the way.
    let at = ms(10_000.0);
    assert_eq!(slide.follow(0.6, false), 0.6);
    // Then it goes on from there over its own slide, without a jump.
    let first = slide.update(false, at, &theme);
    assert!((first - 0.6).abs() < 1e-6, "{first}");
    let half = slide.update(false, at + ms(theme.toolbar_slide_ms / 2.0), &theme);
    assert!(half > 0.0 && half < 0.6, "{half}");
    assert_eq!(
        slide.update(false, at + ms(theme.toolbar_slide_ms), &theme),
        0.0
    );
}

#[test]
fn a_pins_value_is_smaller_than_its_label() {
    let theme = pin_theme(&Theme::default());
    assert!(theme.value_text_size < pins::CARD_LABEL);
    assert!(theme.value_text_size < theme.caption_size);
}
