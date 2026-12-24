//! The toast's steady state does not touch the allocator: `Toast` input on the update side
//! and `ToastView::push` with the action button on the draw side once the texts are laid out.

use std::sync::Arc;

use slam_render::atlas::{AtlasRegion, UvRect};
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_render::textures::TextureId;
use slam_render::{Extent, Limits, Origin};
use slam_testkit::assert_no_alloc;
use slam_text::{FontRegistry, GlyphAtlasConfig, glyph_atlas};
use slam_ui::theme::Theme;
use slam_ui::toast::{Toast, ToastEntry, ToastLabels, ToastText, ToastView};

slam_testkit::install_counting_allocator!();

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
fn a_toast_with_a_button_pushes_and_follows_the_pointer_without_allocating() {
    let theme = Theme::default();
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(LIMITS)).unwrap();
    let labels = ToastLabels {
        entries: vec![ToastEntry {
            title: "Skin exported".into(),
            hint: String::new(),
        }],
        action: "Open folder".into(),
    };
    let mut view = ToastView::new(registry, theme, &labels);
    let words = ToastText {
        key: 1,
        text: Arc::from("monkvax 2026.osk · exports"),
    };
    let mut toast = Toast::new(&theme);
    toast.show_dynamic_action(0, 1_000_000);
    toast.mark_success();
    let layout = toast.layout(1280.0, 720.0, &theme);
    let button = layout.action.unwrap();
    let [bx, by] = button.centre();
    let mut shapes = ShapeBatch::with_capacity(256);
    let mut text = SpriteBatch::with_capacity(1024);
    let mut frame = |x: f32, y: f32| {
        shapes.clear();
        text.clear();
        toast.pointer(x, y, &layout, 2_000_000_000);
        toast.tick(2_000_000_000);
        view.push(
            &mut shapes,
            &mut text,
            &mut glyphs,
            &toast.frame(),
            &words,
            1280.0,
            720.0,
            2_000_000_000,
            white(),
        );
    };
    // Warm: the text is laid out for this window, the glyphs are rasterised.
    frame(0.0, 0.0);
    frame(bx, by);
    assert_no_alloc(|| {
        for i in 0..10 {
            if i % 2 == 0 {
                frame(bx, by);
            } else {
                frame(0.0, 0.0);
            }
        }
    });
}

#[test]
fn prepared_notification_cards_draw_and_scroll_without_allocating() {
    use slam_ui::notifications::{
        NotificationContent, NotificationFilter, NotificationGroup, NotificationItem,
        NotificationKind, NotificationLabels, NotificationPanel, NotificationView,
    };
    let theme = Theme::default();
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(LIMITS)).unwrap();
    let labels = NotificationLabels {
        title: "Notifications".into(),
        clear: "Clear".into(),
        empty: "Nothing here".into(),
        groups: ["Now", "Screenshots", "Import", "System"].map(String::from),
        filters: ["All", "Downloads", "Screenshots", "System"].map(String::from),
    };
    let items = (0..20)
        .map(|id| NotificationItem {
            id,
            group: if id < 10 {
                NotificationGroup::Screenshots
            } else {
                NotificationGroup::Import
            },
            title: "Screenshot saved".into(),
            body: "An exceptionally long file name that wraps over several lines".into(),
            time: "12:45".into(),
            action: Some("Open folder".into()),
            read: false,
            kind: NotificationKind::Success,
            icon: None,
            progress: None,
        })
        .collect();
    let content = NotificationContent::prepare(items, labels, registry, &theme, 1280.0, 720.0);
    let mut panel = NotificationPanel::new();
    panel.open(1, &theme);
    panel.replace_content(None, &content, 1, &theme);
    let view = NotificationView::new(theme);
    let mut shapes = ShapeBatch::with_capacity(256);
    let mut text = SpriteBatch::with_capacity(4096);
    let mut frame = |panel: &mut NotificationPanel, now_ns| {
        shapes.clear();
        text.clear();
        panel.wheel(-80.0, &content, now_ns, &theme);
        panel.pointer_at([1110.0, 330.0], &content, now_ns, &theme);
        view.push(
            &mut shapes,
            &mut text,
            &mut glyphs,
            &panel.frame(now_ns, &theme, &content),
            &content,
            now_ns,
            white(),
        );
    };
    frame(&mut panel, 1_000_000_000);
    frame(&mut panel, 2_000_000_000);
    // Both lists of a change of category are warm.
    for filter in NotificationFilter::ALL {
        panel.set_filter(filter, 2_000_000_000, &theme);
        frame(&mut panel, 2_050_000_000);
        frame(&mut panel, 2_500_000_000);
    }
    assert_no_alloc(|| {
        for i in 0..10 {
            frame(&mut panel, 3_000_000_000 + i * 100_000_000);
        }
        for (i, filter) in NotificationFilter::ALL.into_iter().enumerate() {
            let now = 4_000_000_000 + i as u64 * 1_000_000_000;
            panel.set_filter(filter, now, &theme);
            frame(&mut panel, now + 100_000_000);
        }
    });
}

#[test]
fn the_welcome_window_moves_and_turns_its_pages_without_allocating() {
    use slam_ui::welcome::{
        Badge, Block, Choice, MAX_WELCOME_GLYPHS, MAX_WELCOME_SHAPES, Page, Scene, Setting, Value,
        Welcome, WelcomeContent, WelcomeView,
    };
    let theme = Theme::default();
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(LIMITS)).unwrap();
    let laid = |step, blocks| {
        let page = Page {
            step,
            title: "A title".into(),
            blocks,
            ..Page::default()
        };
        let fonts = Arc::clone(&registry);
        Arc::new(WelcomeContent::new(&page, fonts, &theme, 1280.0, 720.0))
    };
    let first = laid(
        0,
        vec![
            Block::Choices(vec![Choice {
                title: "One".into(),
                selected: true,
                enabled: true,
                badge: Badge::Good("found".into()),
                ..Choice::default()
            }]),
            Block::Settings(vec![(
                "Sound".into(),
                vec![Setting {
                    id: 1,
                    label: "Volume".into(),
                    note: String::new(),
                    value: Value::Slider(0.5, "50%".into()),
                }],
            )]),
        ],
    );
    let second = laid(
        1,
        vec![Block::Guide {
            tabs: vec!["Menu".into(), "Songs".into()],
            tab: 0,
            scene: Scene::SongSelect,
            place: 1,
            title: "Mods".into(),
            note: "What they do".into(),
            how: vec!["Open them".into(), "Pick some".into()],
            key: Some(("F1".into(), "press".into(), false)),
        }],
    );
    let mut window = Welcome::default();
    window.open(first, 0, &theme);
    let view = WelcomeView::new(theme);
    let mut shapes = ShapeBatch::with_capacity(MAX_WELCOME_SHAPES);
    let mut text = SpriteBatch::with_capacity(MAX_WELCOME_GLYPHS);
    let mut frame = |window: &mut Welcome, now_ns: u64| {
        shapes.clear();
        text.clear();
        window.pointer([now_ns as f32 / 2e6 % 1280.0, 300.0], now_ns);
        let leaving = window.leaving(now_ns, &theme).cloned();
        let content = Arc::clone(window.content().unwrap());
        view.push(
            &mut shapes,
            &mut text,
            &mut glyphs,
            &window.frame(now_ns, &theme),
            &content,
            leaving.as_deref(),
            window.swapped(now_ns, &theme).map(|page| &**page),
            None,
            &|_, _| Some(white()),
            white(),
        );
    };
    // Warm: the glyphs of both pages are rasterised.
    frame(&mut window, 900_000_000);
    window.show(second, 1_000_000_000);
    frame(&mut window, 1_150_000_000);
    frame(&mut window, 2_000_000_000);
    assert_no_alloc(|| {
        for i in 0..40 {
            frame(&mut window, 1_000_000_000 + i * 20_000_000);
        }
    });
}
