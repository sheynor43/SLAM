//! The layout audit: at several window sizes, in both languages, every text of the results
//! screen B and its miss browser stays inside the box it is drawn on and runs into no other.

use std::sync::Arc;

use slam_render::Limits;
use slam_render::atlas::{AtlasRegion, UvRect};
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_render::textures::TextureId;
use slam_render::{Extent, Origin};
use slam_text::{FontRegistry, GlyphAtlasConfig, glyph_atlas};
use slam_ui::i18n::Localizer;
use slam_ui::menu::Rect;
use slam_ui::results::audit::{self, Item};
use slam_ui::results::misses::MissBrowser;
use slam_ui::results::{Results, ResultsSnapshot};
use slam_ui::screen::{Pose, Stage};
use slam_ui::theme::Theme;

use super::{data, detail};
use crate::settings::Settings;
use crate::shell::Rows;
use crate::shell::language::interface_views;

const LIMITS: Limits = Limits {
    max_texture_size: 4096,
    max_uniform_block_size: 16384,
    max_uniform_buffer_slots: 12,
    max_texture_slots: 16,
};

const SIZES: [(f32, f32); 9] = [
    (1280.0, 720.0),
    (1280.0, 1024.0),
    (1920.0, 1017.0),
    (2560.0, 1080.0),
    (1366.0, 768.0),
    (1600.0, 900.0),
    (1920.0, 1080.0),
    (1920.0, 1200.0),
    (2560.0, 1440.0),
];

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

fn inside(inner: &Rect, outer: &Rect, slack: f32) -> bool {
    inner.x >= outer.x - slack
        && inner.y >= outer.y - slack
        && inner.x + inner.width <= outer.x + outer.width + slack
        && inner.y + inner.height <= outer.y + outer.height + slack
}

fn contains(r: &Rect, p: [f32; 2]) -> bool {
    p[0] >= r.x && p[1] >= r.y && p[0] <= r.x + r.width && p[1] <= r.y + r.height
}

fn overlap(a: &Rect, b: &Rect) -> f32 {
    let w = (a.x + a.width).min(b.x + b.width) - a.x.max(b.x);
    let h = (a.y + a.height).min(b.y + b.height) - a.y.max(b.y);
    if w > 0.0 && h > 0.0 { w * h } else { 0.0 }
}

/// What is wrong in one drawing: texts outside their box, texts on top of each other.
fn problems(items: &[Item], start: usize) -> Vec<String> {
    let mut out = Vec::new();
    let texts: Vec<(usize, &Rect, &Rect, &String)> = items
        .iter()
        .enumerate()
        .skip(start)
        .filter_map(|(i, item)| match item {
            Item::Text(r, ink, s) if !s.trim().is_empty() && r.width > 0.0 => Some((i, r, ink, s)),
            _ => None,
        })
        .collect();
    for &(i, r, ink, s) in &texts {
        let centre = [r.x + r.width / 2.0, r.y + r.height / 2.0];
        let area = r.width * r.height;
        let container = items[start..i]
            .iter()
            .filter_map(|item| match item {
                Item::Rect(b) if contains(b, centre) && b.width * b.height > area => Some(b),
                _ => None,
            })
            .min_by(|a, b| (a.width * a.height).total_cmp(&(b.width * b.height)));
        let Some(b) = container else { continue };
        if !inside(ink, b, 0.5) {
            out.push(format!(
                "{s:?} at {:.0},{:.0} {:.0}x{:.0} leaves its box {:.0},{:.0} {:.0}x{:.0}",
                r.x, r.y, r.width, r.height, b.x, b.y, b.width, b.height
            ));
            continue;
        }
        // In a box hardly taller than its texts (a tile, a chip, a button), the ink keeps
        // clear of the top and bottom edges.
        if b.height < 4.0 * r.height && s.chars().any(char::is_alphanumeric) {
            let room = (0.25 * ink.height).max(3.0);
            let above = ink.y - b.y;
            let below = b.y + b.height - (ink.y + ink.height);
            if above < room || below < room {
                out.push(format!(
                    "{s:?} at {:.0},{:.0} is {above:.1} px from its box's top and {below:.1} px from its bottom (box {:.0}x{:.0})",
                    r.x, r.y, b.width, b.height
                ));
            }
        }
    }
    for (n, &(_, a, ia, sa)) in texts.iter().enumerate() {
        for &(_, b, ib, sb) in &texts[n + 1..] {
            if overlap(ia, ib) > 2.0 {
                out.push(format!(
                    "{sa:?} at {:.0},{:.0} runs into {sb:?} at {:.0},{:.0}",
                    a.x, a.y, b.x, b.y
                ));
            }
        }
    }
    out
}

fn snapshot(language: &str, browser: Option<usize>, old: bool) -> ResultsSnapshot {
    let detail = detail(old);
    let mut snapshot = Results::new(data(language))
        .snapshot()
        .settled(Some(Arc::new(detail)));
    if let Some(selected) = browser {
        let mut b = MissBrowser::open(selected, 0);
        let miss = snapshot.detail.as_ref().map(|d| d.misses[selected].clone());
        if let Some(miss) = miss {
            let span = [
                miss.trajectory
                    .first()
                    .map_or(0.0, |p| p.time - miss.target_ms),
                miss.trajectory
                    .last()
                    .map_or(0.0, |p| p.time - miss.target_ms),
            ];
            b.set_source(slam_ui::results::preview::PreviewSource::Cursor { span }, 0);
            b.playback.playing = false;
        }
        snapshot.browser = Some(b);
    }
    snapshot
}

fn audit_all() -> Vec<String> {
    let settings = Settings::default();
    let theme = Theme::default();
    let mut found = Vec::new();
    for language in ["en", "ru"] {
        let registry = Arc::new(FontRegistry::with_builtin());
        let localizer = Localizer::builtin().unwrap();
        localizer.set_language(language).unwrap();
        let rows = Rows::new(&settings);
        let views = interface_views(&registry, theme, &localizer, &rows, &settings);
        let mut view = views.results;
        let mut glyphs = glyph_atlas(registry, &GlyphAtlasConfig::new(LIMITS)).unwrap();
        let mut shapes = ShapeBatch::with_capacity(4096);
        let mut text = SpriteBatch::with_capacity(16384);
        let cases = [
            ("screen", None, false),
            ("old record", None, true),
            ("browser 0", Some(0), false),
            ("browser 2", Some(2), false),
            ("browser 4", Some(4), false),
        ];
        for (name, browser, old) in cases {
            let snap = snapshot(language, browser, old);
            for (w, h) in SIZES {
                for _ in 0..2 {
                    shapes.clear();
                    text.clear();
                    audit::start();
                    let split = view.push(
                        &mut shapes,
                        &mut text,
                        &mut glyphs,
                        w,
                        h,
                        &snap,
                        Pose {
                            opacity: 1.0,
                            offset: 0.0,
                            scale: 1.0,
                            stage: Stage::Rest,
                        },
                        white(),
                        10_000_000_000,
                    );
                    let items = audit::take();
                    let _ = split;
                    // The browser covers the screen: only its own drawing counts then.
                    let start = if browser.is_some() {
                        items
                            .iter()
                            .rposition(|i| matches!(i, Item::Rect(r) if r.width > w * 0.5 && r.height > h * 0.5))
                            .unwrap_or(0)
                    } else {
                        0
                    };
                    let p = problems(&items, start);
                    if !p.is_empty() {
                        found.extend(
                            p.into_iter()
                                .map(|p| format!("{language} {name} {w}x{h}: {p}")),
                        );
                    }
                }
            }
        }
    }
    found.sort();
    found.dedup();
    found
}

#[test]
fn every_text_stays_in_its_box() {
    let found = audit_all();
    assert!(
        found.is_empty(),
        "{} problems:\n{}",
        found.len(),
        found.join("\n")
    );
}
