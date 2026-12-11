//! The widgets' steady state does not touch the allocator: input on the update side and
//! `View::push` on the draw side once warm, including a slider whose text changes.

use std::sync::Arc;

use slam_render::atlas::{AtlasRegion, UvRect};
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_render::textures::TextureId;
use slam_render::{Extent, Limits, Origin};
use slam_testkit::assert_no_alloc;
use slam_text::{FontRegistry, GlyphAtlasConfig, glyph_atlas};
use slam_ui::menu::Rect;
use slam_ui::theme::Theme;
use slam_ui::widgets::{
    Dropdown, DropdownInput, DropdownLayout, DropdownView, KeyBind, KeyBindInput, KeyBindLayout,
    KeyBindView, Slider, SliderInput, SliderLayout, SliderView, Toggle, ToggleInput, ToggleLayout,
    ToggleView,
};

slam_testkit::install_counting_allocator!();

const BOUNDS: Rect = Rect {
    x: 100.0,
    y: 100.0,
    width: 400.0,
    height: 40.0,
};

const LIMITS: Limits = Limits {
    max_texture_size: 4096,
    max_uniform_block_size: 16384,
    max_uniform_buffer_slots: 12,
    max_texture_slots: 16,
};

fn white() -> AtlasRegion {
    AtlasRegion {
        texture: TextureId(0),
        origin: Origin::new(0, 0),
        size: Extent::new(1, 1),
        uv: UvRect {
            u0: 0.0,
            v0: 0.0,
            u1: 1.0,
            v1: 1.0,
        },
    }
}

#[test]
fn widget_input_does_not_allocate() {
    let theme = Theme::default();
    let mut toggle = Toggle::new(false);
    let mut slider = Slider::new(0.0, 100.0, 0.5, 10.0);
    let mut dropdown = Dropdown::new(3, 0);
    let mut keybind = KeyBind::new();
    let tl = ToggleLayout::new(BOUNDS, &theme, 1.0);
    let sl = SliderLayout::new(BOUNDS, &theme, 1.0);
    let dl = DropdownLayout::new(BOUNDS, 3, 1.0);
    let kl = KeyBindLayout::new(BOUNDS, 1.0);
    assert_no_alloc(|| {
        for input in [
            ToggleInput::Activate,
            ToggleInput::PointerPress { x: 110.0, y: 110.0 },
        ] {
            std::hint::black_box(toggle.input(input, &tl));
        }
        for input in [
            SliderInput::Increase,
            SliderInput::DecreaseCoarse,
            SliderInput::PointerPress { x: 150.0, y: 110.0 },
            SliderInput::PointerMove { x: 300.0, y: 110.0 },
            SliderInput::PointerRelease,
        ] {
            std::hint::black_box(slider.input(input, &sl));
        }
        for input in [
            DropdownInput::Activate,
            DropdownInput::Down,
            DropdownInput::PointerMove { x: 150.0, y: 150.0 },
            DropdownInput::PointerPress { x: 150.0, y: 150.0 },
            DropdownInput::Back,
        ] {
            std::hint::black_box(dropdown.input(input, &dl));
        }
        for input in [
            KeyBindInput::Activate,
            KeyBindInput::Captured(7_u32),
            KeyBindInput::PointerPress { x: 110.0, y: 110.0 },
            KeyBindInput::Back,
        ] {
            std::hint::black_box(keybind.input(input, &kl));
        }
    });
}

#[test]
fn widget_views_push_without_allocating_once_warm() {
    let theme = Theme::default();
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(LIMITS)).unwrap();
    let toggle_view = ToggleView::new(theme);
    let mut slider_view = SliderView::new(Arc::clone(&registry), theme, 2, " ms");
    let mut dropdown_view = DropdownView::new(
        Arc::clone(&registry),
        theme,
        &[
            "One",
            "Two",
            "A very long option name that cannot fit the box",
        ],
    );
    let mut keybind_view = KeyBindView::new(Arc::clone(&registry), theme, "Press a key", "Z");

    let tl = ToggleLayout::new(BOUNDS, &theme, 1.0);
    let sl = SliderLayout::new(BOUNDS, &theme, 1.0);
    let dl = DropdownLayout::new(BOUNDS, 3, 1.0);
    let kl = KeyBindLayout::new(BOUNDS, 1.0);
    let toggle = Toggle::new(true);
    let mut slider = Slider::new(-100.0, 100.0, 0.01, 0.0);
    let mut dropdown = Dropdown::new(3, 1);
    let mut keybind = KeyBind::new();
    slider_view.request_glyphs(&mut glyphs);
    dropdown_view.request_glyphs(&mut glyphs);
    keybind_view.request_glyphs(&mut glyphs);
    let (mut shapes, mut text) = (
        ShapeBatch::with_capacity(256),
        SpriteBatch::with_capacity(1024),
    );

    let clock = std::cell::Cell::new(0_u64);
    let mut frame = |slider: &Slider, dropdown: &Dropdown, keybind: &KeyBind, glyphs: &mut _| {
        shapes.clear();
        text.clear();
        toggle_view.push(&mut shapes, &toggle, &tl, 0.5, white());
        slider_view.push(&mut shapes, &mut text, glyphs, slider, &sl, 0.5, white(), 0);
        let now = clock.get();
        clock.set(now + 137_000_000);
        dropdown_view.push(
            &mut shapes,
            &mut text,
            glyphs,
            dropdown,
            &dl,
            0.5,
            white(),
            now,
        );
        keybind_view.push(&mut shapes, &mut text, glyphs, keybind, &kl, 0.5, white());
    };

    // Warm: lay texts out at this scale, show the longest value and request glyphs.
    slider.set(-100.0);
    frame(&slider, &dropdown, &keybind, &mut glyphs);
    dropdown.input(DropdownInput::Activate, &dl);
    keybind.input(KeyBindInput::<u32>::Activate, &kl);
    frame(&slider, &dropdown, &keybind, &mut glyphs);
    frame(&slider, &dropdown, &keybind, &mut glyphs);

    assert_no_alloc(|| {
        for _ in 0..5 {
            frame(&slider, &dropdown, &keybind, &mut glyphs);
        }
        // The slider's text changes every frame.
        for i in 0..50 {
            slider.set(f64::from(i) * 3.37 - 100.0);
            frame(&slider, &dropdown, &keybind, &mut glyphs);
        }
    });
    assert!(shapes.len() > 6);
}

#[test]
fn a_slider_shows_its_zero_text_without_allocating_once_warm() {
    let theme = Theme::default();
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(LIMITS)).unwrap();
    let mut view =
        SliderView::new(Arc::clone(&registry), theme, 0, "%").with_zero_text("Выключено");
    let layout = SliderLayout::new(BOUNDS, &theme, 1.0);
    let mut slider = Slider::new(0.0, 100.0, 1.0, 20.0);
    view.request_glyphs(&mut glyphs);
    let (mut shapes, mut text) = (
        ShapeBatch::with_capacity(256),
        SpriteBatch::with_capacity(1024),
    );
    let mut frame = |slider: &Slider, glyphs: &mut _| {
        shapes.clear();
        text.clear();
        view.push(
            &mut shapes,
            &mut text,
            glyphs,
            slider,
            &layout,
            0.5,
            white(),
            0,
        );
    };

    // Warm on numbers only: the zero text is first shown inside the checked frames.
    frame(&slider, &mut glyphs);
    slider.set(100.0);
    frame(&slider, &mut glyphs);

    assert_no_alloc(|| {
        for value in [0.0, 20.0, 0.0, 100.0, 0.0] {
            slider.set(value);
            frame(&slider, &mut glyphs);
        }
    });
}

#[test]
fn typing_a_slider_value_does_not_allocate_once_warm() {
    let theme = Theme::default();
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(LIMITS)).unwrap();
    let mut view = SliderView::new(Arc::clone(&registry), theme, 1, " ms");
    let layout = SliderLayout::new(BOUNDS, &theme, 1.0);
    let mut slider = Slider::new(0.0, 100.0, 0.1, 20.0);
    view.request_glyphs(&mut glyphs);
    let (mut shapes, mut text) = (
        ShapeBatch::with_capacity(256),
        SpriteBatch::with_capacity(1024),
    );
    let mut now = 0_u64;
    let mut frame = |slider: &Slider, glyphs: &mut _| {
        shapes.clear();
        text.clear();
        now += 137_000_000;
        view.push(
            &mut shapes,
            &mut text,
            glyphs,
            slider,
            &layout,
            0.5,
            white(),
            now,
        );
    };

    // Warm: type the longest text once.
    slider.input(SliderInput::Activate, &layout);
    for c in "-0123456789.0123456789".chars() {
        slider.input(SliderInput::Type(c), &layout);
        frame(&slider, &mut glyphs);
    }
    slider.input(SliderInput::Back, &layout);
    frame(&slider, &mut glyphs);

    assert_no_alloc(|| {
        slider.input(SliderInput::Activate, &layout);
        for c in "42.5".chars() {
            slider.input(SliderInput::Type(c), &layout);
            frame(&slider, &mut glyphs);
        }
        slider.input(SliderInput::Erase, &layout);
        frame(&slider, &mut glyphs);
        slider.input(SliderInput::Activate, &layout);
        frame(&slider, &mut glyphs);
    });
}

#[test]
fn the_new_controls_push_without_allocating_once_warm() {
    use slam_ui::widgets::{
        Button, ButtonIcon, ButtonInput, ButtonKind, ButtonLayout, ButtonView, HoldShape, HoldView,
        LinkTile, LinkTileView, Segmented, SegmentedLayout, SegmentedView,
    };
    let theme = Theme::default();
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(LIMITS)).unwrap();
    let mut button_view = ButtonView::new(
        Arc::clone(&registry),
        theme,
        "Reset to a very long default value name",
        Some(ButtonIcon::Char('>')),
    );
    let mut seg_view = SegmentedView::new(Arc::clone(&registry), theme, &["One", "Two", "Three"]);
    let mut tile_view = LinkTileView::new(
        Arc::clone(&registry),
        theme,
        ButtonIcon::Char('>'),
        "GitHub",
        "Source and issues",
    );
    let ring = HoldView::new(theme, HoldShape::Ring);
    button_view.request_glyphs(&mut glyphs);
    seg_view.request_glyphs(&mut glyphs);
    tile_view.request_glyphs(&mut glyphs);
    let bl = ButtonLayout::new(BOUNDS, 1.0);
    let sl = SegmentedLayout::new(BOUNDS, 3, &theme, 1.0);
    let mut button = Button::new(ButtonKind::Danger).with_hold(&theme);
    button.set_focused(true);
    let mut seg = Segmented::new(3, 0);
    seg.set_focused(true);
    let tile = LinkTile::new();
    let (mut shapes, mut text) = (
        ShapeBatch::with_capacity(512),
        SpriteBatch::with_capacity(1024),
    );
    let mut frame = |button: &Button, seg: &Segmented, now: u64, glyphs: &mut _| {
        shapes.clear();
        text.clear();
        button_view.push(
            &mut shapes,
            &mut text,
            glyphs,
            button,
            &bl,
            0.5,
            white(),
            now,
        );
        seg_view.push(&mut shapes, &mut text, glyphs, seg, &sl, 0.5, white(), now);
        tile_view.push(&mut shapes, &mut text, glyphs, &tile, &bl, 0.5, white(), 0);
        ring.push(
            &mut shapes,
            button.hold().unwrap(),
            &BOUNDS,
            theme.error,
            0.5,
            now,
            white(),
            1.0,
        );
    };
    button.input(ButtonInput::PointerPress { x: 120.0, y: 110.0 }, &bl, 0);
    frame(&button, &seg, 0, &mut glyphs);
    frame(&button, &seg, 1, &mut glyphs);
    assert_no_alloc(|| {
        for i in 0..50_u64 {
            let now = i * 20_000_000;
            std::hint::black_box(button.update(now));
            std::hint::black_box(button.input(
                ButtonInput::PointerMove { x: 120.0, y: 110.0 },
                &bl,
                now,
            ));
            std::hint::black_box(seg.input_at(
                slam_ui::widgets::SegmentedInput::Activate,
                &sl,
                now,
                180_000_000,
            ));
            frame(&button, &seg, now, &mut glyphs);
        }
    });
}

#[test]
fn the_text_field_and_the_small_views_do_not_allocate_once_warm() {
    use slam_ui::widgets::{
        BadgeKind, BadgeView, ButtonIcon, TextField, TextFieldInput, TextFieldLayout,
        TextFieldView, Tooltip, TooltipInput, TooltipLayout, TooltipView, ValueLineView,
    };
    let theme = Theme::default();
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(LIMITS)).unwrap();
    let mut field_view = TextFieldView::new(
        Arc::clone(&registry),
        theme,
        "Type to search",
        Some(ButtonIcon::Char('>')),
    );
    field_view.set_error_text("Folder not found");
    let mut tip_view = TooltipView::new(
        Arc::clone(&registry),
        theme,
        "?",
        "Smaller buffer, lower latency, but it crackles if the CPU cannot keep up.",
    );
    let mut badge = BadgeView::new(Arc::clone(&registry), theme, BadgeKind::Restart, "Restart");
    let mut line = ValueLineView::new(Arc::clone(&registry), theme, "~ ", " ms");
    field_view.request_glyphs(&mut glyphs);
    tip_view.request_glyphs(&mut glyphs);
    badge.request_glyphs(&mut glyphs);
    line.set_value("12.3");
    line.request_glyphs(&mut glyphs);
    let fl = TextFieldLayout::new(BOUNDS, true, &theme, 1.0);
    let size = tip_view.popup_size(1.0);
    let screen = Rect {
        x: 0.0,
        y: 0.0,
        width: 800.0,
        height: 600.0,
    };
    let tl = TooltipLayout::new(120.0, 60.0, size, &screen, &theme, 1.0);
    let mut field = TextField::new();
    field.set_focused(true);
    field.set_error(true);
    let mut tip = Tooltip::new(&theme);
    tip.input(TooltipInput::Activate, &tl, 0);
    let (mut shapes, mut text) = (
        ShapeBatch::with_capacity(512),
        SpriteBatch::with_capacity(2048),
    );
    let mut frame =
        |field: &TextField, tip: &Tooltip, line: &mut ValueLineView, now: u64, glyphs: &mut _| {
            shapes.clear();
            text.clear();
            field_view.push(
                &mut shapes,
                &mut text,
                glyphs,
                field,
                &fl,
                0.5,
                white(),
                now,
            );
            tip_view.push(&mut shapes, &mut text, glyphs, tip, &tl, 0.5, white(), now);
            badge.push(
                &mut shapes,
                &mut text,
                glyphs,
                10.0,
                10.0,
                1.0,
                0.5,
                white(),
            );
            line.push(&mut text, glyphs, &BOUNDS, 1.0, 0.5);
        };
    // Warm: the glyphs the typing will show, and one frame of each.
    for c in "abcdef abcdef abcdef abcdef abcdef abcdef abcdef abcdef".chars() {
        field.input(TextFieldInput::Type(c), &fl);
    }
    frame(&field, &tip, &mut line, 0, &mut glyphs);
    frame(&field, &tip, &mut line, 1, &mut glyphs);
    field.input(TextFieldInput::Clear, &fl);
    frame(&field, &tip, &mut line, 2, &mut glyphs);
    assert_no_alloc(|| {
        for i in 0..40_u64 {
            let c = ['a', 'b', 'c', 'd', 'e', 'f', ' '][(i % 7) as usize];
            std::hint::black_box(field.input(TextFieldInput::Type(c), &fl));
            if i % 9 == 8 {
                std::hint::black_box(field.input(TextFieldInput::Erase, &fl));
                std::hint::black_box(field.input(TextFieldInput::EraseWord, &fl));
            }
            tip.update(i * 30_000_000);
            frame(&field, &tip, &mut line, i * 30_000_000, &mut glyphs);
        }
    });
}

/// The hold ring (a smooth arc of short bars) and the dashed outline of an empty slot write
/// only into a batch that has room.
#[test]
fn the_hold_ring_and_the_dashed_outline_do_not_allocate() {
    use slam_ui::widgets::{
        DASHED_OUTLINE_MAX, HoldConfirm, HoldInput, HoldLayout, HoldShape, HoldView, RING_SEGMENTS,
        push_dashed_outline,
    };
    let theme = Theme::default();
    let layout = HoldLayout {
        bounds: BOUNDS,
        scale: 1.0,
    };
    let mut hold = HoldConfirm::new(&theme);
    hold.input(HoldInput::PointerPress { x: 120.0, y: 120.0 }, &layout, 0);
    let ring = HoldView::new(theme, HoldShape::Ring);
    let mut shapes = ShapeBatch::with_capacity(RING_SEGMENTS + 2 + DASHED_OUTLINE_MAX);
    assert_no_alloc(|| {
        for step in 0..20_u64 {
            shapes.clear();
            ring.push(
                &mut shapes,
                &hold,
                &BOUNDS,
                theme.error,
                1.0,
                step * 50_000_000,
                white(),
                1.0,
            );
            push_dashed_outline(&mut shapes, white(), &BOUNDS, 9.0, 1.5, theme.error);
        }
    });
    assert!(shapes.len() > RING_SEGMENTS);
}
