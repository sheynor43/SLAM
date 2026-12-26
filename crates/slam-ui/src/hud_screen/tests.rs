use std::sync::Arc;

use slam_render::atlas::{AtlasRegion, UvRect};
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_render::textures::TextureId;
use slam_render::{Extent, Limits, Origin};
use slam_text::{FontRegistry, GlyphAtlasConfig, glyph_atlas};

use super::*;
use crate::i18n::Localizer;
use crate::menu::Rect;
use crate::results::pen::audit;

const MS: u64 = 1_000_000;

fn labels(language: &str) -> HudScreenLabels {
    let loc = Localizer::builtin().unwrap();
    loc.set_language(language).unwrap();
    HudScreenLabels::from_localizer(&loc)
}

fn row(name: &str, note: &str, badge: Badge, builtin: bool) -> LayoutRow {
    LayoutRow {
        name: name.to_owned(),
        note: note.to_owned(),
        badge,
        builtin,
    }
}

fn rows() -> Arc<[LayoutRow]> {
    Arc::from([
        row(
            "Как в stable",
            "Расположение stable, цифры и полосы из текущего скина",
            Badge::FollowsSkin,
            true,
        ),
        row(
            "Как в лазере",
            "Раскладка, сохранённая в скине: nm monkvax 2026, 10 элементов",
            Badge::FollowsSkin,
            true,
        ),
        row(
            "Мой HUD",
            "Спрайты и шрифты лежат внутри раскладки",
            Badge::Independent,
            false,
        ),
        row(
            "stable + meter 1.3 with a rather long name of its own",
            "Цифры берутся из текущего скина",
            Badge::SkinSprites,
            false,
        ),
    ])
}

fn layout_of(width: f32, height: f32, theme: &Theme, rows: &[LayoutRow]) -> ScreenLayout {
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut measure = HudMeasure::new(registry, theme, &labels("ru"));
    ScreenLayout::new(width, height, theme, &mut measure, rows, false)
}

fn layout() -> ScreenLayout {
    layout_of(1920.0, 1080.0, &Theme::default(), &rows())
}

fn skins(n: usize) -> Arc<[Box<str>]> {
    (0..n)
        .map(|i| format!("skin {i}").into_boxed_str())
        .collect()
}

fn screen() -> HudScreen {
    let mut s = HudScreen::new(0);
    s.set_rows(rows(), Some(0), 0);
    s.set_skins(skins(20), 0);
    s
}

fn key(s: &mut HudScreen, input: SettingsInput) -> Option<ScreenEvent> {
    s.input(input, &layout(), MS)
}

fn press(s: &mut HudScreen, r: Rect, now: u64) -> Option<ScreenEvent> {
    let [x, y] = r.centre();
    let l = layout();
    let event = s.input(SettingsInput::PointerPress { x, y }, &l, now);
    if s.frame.hold_since.is_none() {
        s.input(SettingsInput::PointerRelease, &l, now);
    }
    event
}

fn card(row: usize) -> Rect {
    layout().card_rect(row, 0.0).unwrap()
}

fn header(button: Button) -> Rect {
    layout().buttons[Button::HEADER.iter().position(|b| *b == button).unwrap()]
}

#[test]
fn selection_by_pointer_and_keys_is_reported() {
    let mut s = screen();
    assert_eq!(press(&mut s, card(2), MS), Some(ScreenEvent::Selected(2)));
    assert_eq!(s.selected(), 2);
    assert_eq!(
        key(&mut s, SettingsInput::Down),
        Some(ScreenEvent::Selected(3))
    );
    assert_eq!(
        key(&mut s, SettingsInput::Down),
        Some(ScreenEvent::Selected(0))
    );
    assert_eq!(
        key(&mut s, SettingsInput::Up),
        Some(ScreenEvent::Selected(3))
    );
}

#[test]
fn keys_walk_the_cards_in_the_order_shown() {
    let mixed: Arc<[LayoutRow]> = Arc::from([
        row("mine", "", Badge::Independent, false),
        row("stable", "", Badge::FollowsSkin, true),
    ]);
    let l = layout_of(1920.0, 1080.0, &Theme::default(), &mixed);
    assert_eq!(l.order(), [1, 0]);
}

#[test]
fn activation_by_enter_button_and_double_press() {
    let mut s = screen();
    // Row 0 is active already.
    assert!(!s.enabled(Button::Activate));
    assert_eq!(key(&mut s, SettingsInput::Activate), None);
    key(&mut s, SettingsInput::Down);
    assert_eq!(
        key(&mut s, SettingsInput::Activate),
        Some(ScreenEvent::Activate(1))
    );
    assert_eq!(
        press(&mut s, layout().activate, MS),
        Some(ScreenEvent::Activate(1))
    );
    // A double press, the first of which selects.
    assert_eq!(press(&mut s, card(2), MS), Some(ScreenEvent::Selected(2)));
    assert_eq!(
        press(&mut s, card(2), 200 * MS),
        Some(ScreenEvent::Activate(2))
    );
    // Too slow is not double.
    assert_eq!(press(&mut s, card(2), 2_000 * MS), None);
    assert_eq!(press(&mut s, card(2), 3_000 * MS), None);
}

#[test]
fn edit_by_button_and_by_e_in_either_alphabet() {
    let mut s = screen();
    for c in ['e', 'E', 'у', 'У'] {
        assert_eq!(
            key(&mut s, SettingsInput::Type(c)),
            Some(ScreenEvent::Edit(0))
        );
    }
    assert_eq!(key(&mut s, SettingsInput::Type('x')), None);
    assert_eq!(
        press(&mut s, header(Button::Edit), MS),
        Some(ScreenEvent::Edit(0))
    );
    assert_eq!(
        press(&mut s, header(Button::Duplicate), MS),
        Some(ScreenEvent::Duplicate(0))
    );
    assert_eq!(key(&mut s, SettingsInput::Back), Some(ScreenEvent::Back));
}

#[test]
fn an_empty_list_only_makes_and_imports() {
    let mut s = HudScreen::new(0);
    assert!(s.enabled(Button::New) && s.enabled(Button::Import));
    for b in [Button::Export, Button::Duplicate, Button::Edit] {
        assert!(!s.enabled(b), "{b:?}");
    }
    let empty: Arc<[LayoutRow]> = Arc::from([]);
    s.set_rows(Arc::clone(&empty), None, 0);
    let l = layout_of(1920.0, 1080.0, &Theme::default(), &empty);
    assert_eq!(s.input(SettingsInput::Down, &l, MS), None);
    assert_eq!(s.input(SettingsInput::Type('e'), &l, MS), None);
}

fn rename_icon(row: usize) -> Rect {
    layout().card_icon(&card(row), Button::Rename)
}

#[test]
fn rename_rules() {
    let mut s = screen();
    // A built-in has no rename: the place of the button is just the card.
    assert!(!s.enabled(Button::Rename));
    press(&mut s, rename_icon(0), MS);
    assert!(!s.is_renaming());
    press(&mut s, card(2), 1_000 * MS);
    press(&mut s, rename_icon(2), 2_000 * MS);
    assert!(s.is_renaming());
    for _ in 0.."Мой HUD".chars().count() {
        key(&mut s, SettingsInput::Erase);
    }
    assert_eq!(key(&mut s, SettingsInput::Activate), None);
    assert_eq!(s.message(), Some(Message::NameEmpty));
    for c in "КАК В STABLE".chars() {
        key(&mut s, SettingsInput::Type(c));
    }
    assert_eq!(key(&mut s, SettingsInput::Activate), None);
    assert_eq!(s.message(), Some(Message::NameTaken));
    key(&mut s, SettingsInput::Type('2'));
    assert_eq!(s.message(), None);
    // Arrows and E are not commands while typing.
    assert_eq!(key(&mut s, SettingsInput::Down), None);
    assert_eq!(s.selected(), 2);
    assert_eq!(
        key(&mut s, SettingsInput::Activate),
        Some(ScreenEvent::Rename(2, "КАК В STABLE2".to_owned()))
    );
    assert!(s.is_renaming(), "open until the application answers");
    s.set_rows(rows(), Some(0), 2);
    assert!(!s.is_renaming());
    press(&mut s, rename_icon(2), 3_000 * MS);
    assert_eq!(key(&mut s, SettingsInput::Back), None);
    assert!(!s.is_renaming());
}

#[test]
fn delete_is_a_hold_on_own_rows_only() {
    let mut s = screen();
    let bin = |row| layout().card_icon(&card(row), Button::Delete);
    press(&mut s, bin(0), MS);
    assert_eq!(s.poll(10_000 * MS), None);
    press(&mut s, card(3), 20_000 * MS);
    s.set_hold_ns(500 * MS);
    press(&mut s, bin(3), 30_000 * MS);
    assert_eq!(s.poll(30_100 * MS), None);
    assert_eq!(s.poll(30_600 * MS), Some(ScreenEvent::Delete(3)));
    assert_eq!(s.poll(31_000 * MS), None);
    // Letting go or moving away cancels.
    press(&mut s, bin(3), 40_000 * MS);
    s.input(SettingsInput::PointerRelease, &layout(), 40_100 * MS);
    assert_eq!(s.poll(50_000 * MS), None);
    press(&mut s, bin(3), 60_000 * MS);
    s.input(
        SettingsInput::PointerMove { x: 1.0, y: 1.0 },
        &layout(),
        60_100 * MS,
    );
    assert_eq!(s.poll(70_000 * MS), None);
}

#[test]
fn the_skins_list_opens_scrolls_picks_and_closes() {
    let l = layout();
    let mut s = screen();
    assert_eq!(press(&mut s, l.skin, MS), None);
    assert!(s.dropdown_open());
    let list = l.drop_list(20);
    assert!(list.visible <= DROP_ROWS);
    assert!(list.area.y >= l.skin.y + l.skin.height, "it opens down");
    assert!(list.area.y + list.area.height <= 1080.0);
    // Esc closes it and does not leave.
    assert_eq!(key(&mut s, SettingsInput::Back), None);
    assert!(!s.dropdown_open());
    press(&mut s, l.skin, 2 * MS);
    // A press outside closes it and does nothing else.
    assert_eq!(press(&mut s, card(2), 3 * MS), None);
    assert!(!s.dropdown_open());
    assert_eq!(s.selected(), 0);
    // The wheel scrolls; the row under the pointer is picked.
    press(&mut s, l.skin, 4 * MS);
    let at = Rect {
        height: list.row_height,
        y: list.area.y + list.pad,
        ..list.area
    };
    let [x, y] = at.centre();
    s.input(SettingsInput::PointerMove { x, y }, &l, 5 * MS);
    s.input(SettingsInput::Scroll { lines: 3.0 }, &l, 5 * MS);
    assert_eq!(
        press(&mut s, at, 5_000 * MS),
        Some(ScreenEvent::PreviewSkin(3))
    );
    assert!(!s.dropdown_open());
    // By keys.
    press(&mut s, l.skin, 6_000 * MS);
    key(&mut s, SettingsInput::Down);
    assert_eq!(
        key(&mut s, SettingsInput::Activate),
        Some(ScreenEvent::PreviewSkin(4))
    );
}

#[test]
fn a_long_list_scrolls_to_keep_the_selection_in_view() {
    let many: Arc<[LayoutRow]> = (0..12)
        .map(|i| row(&format!("Layout {i}"), "note", Badge::Independent, false))
        .collect();
    let l = layout_of(1280.0, 720.0, &Theme::default(), &many);
    assert!(l.max_scroll() > 0.0);
    let mut s = HudScreen::new(0);
    s.set_rows(Arc::clone(&many), None, 11);
    s.reveal_selected(&l, MS);
    let scroll = s
        .frame
        .scroll
        .at(10_000 * MS, &Theme::default(), l.max_scroll());
    let card = l.card_rect(11, scroll).unwrap();
    assert!(card.y + card.height <= l.list.y + l.list.height + 0.5);
    s.input(SettingsInput::Down, &l, 10_000 * MS);
    let scroll = s
        .frame
        .scroll
        .at(20_000 * MS, &Theme::default(), l.max_scroll());
    assert_eq!(scroll, 0.0);
}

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

fn overlaps(a: &Rect, b: &Rect) -> bool {
    a.x + 0.5 < b.x + b.width
        && b.x + 0.5 < a.x + a.width
        && a.y + 0.5 < b.y + b.height
        && b.y + 0.5 < a.y + a.height
}

#[test]
fn texts_stay_in_their_places_at_every_size_and_scale() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let limits = Limits {
        max_texture_size: 4096,
        max_uniform_block_size: 16384,
        max_uniform_buffer_slots: 12,
        max_texture_slots: 16,
    };
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(limits)).unwrap();
    let mut shapes = ShapeBatch::with_capacity(512);
    let mut batch = SpriteBatch::with_capacity(8192);
    let mut failures = Vec::new();
    for language in ["en", "ru"] {
        let labels = labels(language);
        for (w, h) in [
            (1920.0, 1080.0),
            (1280.0, 720.0),
            (1280.0, 1024.0),
            (2560.0, 1080.0),
        ] {
            for ui in [0.75, 1.0, 1.4] {
                let theme = Theme::new(crate::theme::ColourScheme::default(), ui);
                let mut view = HudScreenView::new(Arc::clone(&registry), theme, &labels);
                for selected in [0, 2] {
                    let mut s = screen();
                    s.set_rows(rows(), Some(1), selected);
                    let at = format!("{language} {w}x{h} ui {ui} row {selected}");
                    let layout = layout_in(&registry, &labels, w, h, &theme);
                    shapes.clear();
                    batch.clear();
                    audit::start();
                    let overlay = view.push(
                        &mut shapes,
                        &mut batch,
                        &mut glyphs,
                        &s.frame(),
                        w,
                        h,
                        1.0,
                        crate::screen::Stage::Rest,
                        white(),
                        None,
                        u64::MAX / 2,
                    );
                    assert!(overlay.is_none());
                    check(&audit::take(), &layout, &labels, [w, h], &at, &mut failures);
                    check_places(&layout, w, h, &at, &mut failures);
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn layout_in(
    registry: &Arc<FontRegistry>,
    labels: &HudScreenLabels,
    w: f32,
    h: f32,
    theme: &Theme,
) -> ScreenLayout {
    let mut measure = HudMeasure::new(Arc::clone(registry), theme, labels);
    ScreenLayout::new(w, h, theme, &mut measure, &rows(), false)
}

fn check_places(layout: &ScreenLayout, w: f32, h: f32, at: &str, failures: &mut Vec<String>) {
    let window = |r: &Rect| {
        r.x >= -0.5 && r.y >= -0.5 && r.x + r.width <= w + 0.5 && r.y + r.height <= h + 0.5
    };
    let picture = layout.picture_rect();
    for (name, r) in [
        ("list", layout.list),
        ("right", layout.right),
        ("picture", picture),
        ("skin", layout.skin),
        ("activate", layout.activate),
    ] {
        if !window(&r) || r.width <= 0.0 || r.height <= 0.0 {
            failures.push(format!("{at}: {name} {r:?}"));
        }
    }
    for (i, a) in layout.buttons.iter().enumerate() {
        if !window(a) || layout.buttons[..i].iter().any(|b| overlaps(a, b)) {
            failures.push(format!("{at}: button {i} {a:?}"));
        }
        if a.y + a.height > layout.list.y {
            failures.push(format!("{at}: button {i} over the content"));
        }
    }
    if overlaps(&layout.list, &layout.right) || overlaps(&layout.skin, &layout.activate) {
        failures.push(format!("{at}: columns or controls overlap"));
    }
    if layout.right.y + layout.right.height > layout.hint[1] {
        failures.push(format!("{at}: the panel reaches the hints"));
    }
    if (picture.width / picture.height - w / h).abs() > 0.01 {
        failures.push(format!("{at}: picture aspect"));
    }
}

fn check(
    items: &[audit::Item],
    layout: &ScreenLayout,
    labels: &HudScreenLabels,
    [w, h]: [f32; 2],
    at: &str,
    failures: &mut Vec<String>,
) {
    let list = layout.list;
    let bottom = list.y + list.height;
    let texts: Vec<(Rect, &str)> = items
        .iter()
        .filter_map(|item| match item {
            audit::Item::Text(_, ink, text) => Some((*ink, text.as_str())),
            audit::Item::Rect(_) => None,
        })
        // What the list clips away: its texts that reach past its bottom.
        .filter(|(ink, text)| {
            let hint = labels.keys.iter().chain(&labels.hints).any(|h| h == text);
            hint || !(ink.x < list.x + list.width && ink.y + ink.height > bottom)
        })
        .collect();
    assert!(texts.len() > 10, "{at}");
    for (i, (ink, text)) in texts.iter().enumerate() {
        if ink.x < -0.5 || ink.x + ink.width > w + 0.5 || ink.y < -0.5 || ink.y + ink.height > h {
            failures.push(format!("{at}: \"{text}\" leaves the window {ink:?}"));
        }
        let panel = [list, layout.right]
            .into_iter()
            .find(|p| p.contains(ink.x, ink.y + ink.height / 2.0));
        if let Some(p) = panel
            && ink.x + ink.width > p.x + p.width + 0.5
        {
            failures.push(format!("{at}: \"{text}\" leaves its panel"));
        }
        for (other, second) in &texts[..i] {
            if overlaps(ink, other) {
                failures.push(format!("{at}: \"{text}\" over \"{second}\""));
            }
        }
    }
}

#[test]
fn the_open_list_is_a_layer_of_its_own() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let limits = Limits {
        max_texture_size: 4096,
        max_uniform_block_size: 16384,
        max_uniform_buffer_slots: 12,
        max_texture_slots: 16,
    };
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(limits)).unwrap();
    let mut view = HudScreenView::new(registry, Theme::default(), &labels("en"));
    let mut shapes = ShapeBatch::with_capacity(512);
    let mut batch = SpriteBatch::with_capacity(8192);
    let mut s = screen();
    press(&mut s, layout().skin, MS);
    let overlay = view.push(
        &mut shapes,
        &mut batch,
        &mut glyphs,
        &s.frame(),
        1920.0,
        1080.0,
        1.0,
        crate::screen::Stage::Rest,
        white(),
        None,
        10_000 * MS,
    );
    let (shapes_at, text_at) = overlay.expect("an overlay");
    // Text sprites appear once the glyphs are rasterised.
    assert!(shapes_at < shapes.len() && text_at <= batch.len());
}

#[test]
fn thumbnails_have_their_own_textures_and_the_windows_shape() {
    let theme = Theme::default();
    assert_eq!(thumb_size(1920.0, 1080.0, &theme), [208.0, 117.0]);
    let [w, h] = thumb_size(1280.0, 1024.0, &theme);
    assert!((w / h - 1.25).abs() < 1e-3);
    assert_ne!(thumb_texture(0), PREVIEW_TEXTURE);
    assert!(thumb_texture(63).0 < PREVIEW_TEXTURE.0);
    assert_ne!(
        PREVIEW_TEXTURE,
        crate::results::misses_view::PREVIEW_TEXTURE
    );
}

#[test]
fn a_short_click_still_shows_whole_and_a_key_presses_its_button() {
    const MS: u64 = 1_000_000;
    let theme = Theme::default();
    let hit = Hit::Button(Button::New);
    let mut press = Press::down(hit, 0);
    press.release(MS);
    assert!(press.amount(hit, 60 * MS, &theme) > 0.95);
    assert!(press.amount(hit, 600 * MS, &theme) < 0.01);
    assert_eq!(press.amount(Hit::Skin, 60 * MS, &theme), 0.0);
    // Held, it stays in.
    assert_eq!(Press::down(hit, 0).amount(hit, 5_000 * MS, &theme), 1.0);
    assert!(Press::tap(hit, 0).amount(hit, 60 * MS, &theme) > 0.95);
}
