use slam_testkit::{count_allocs, install_counting_allocator};
use slam_text::{
    Align, CJK_FAMILY, FALLBACK_FAMILY, FontError, FontRegistry, HEADING_FAMILY, INTER_FAMILY,
    Layout, LayoutContext, SYMBOLS_2_FAMILY, SYMBOLS_FAMILY, TextStyle, UI_FAMILY, match_weight,
};

install_counting_allocator!();

fn setup() -> (FontRegistry, TextStyle) {
    let reg = FontRegistry::with_builtin();
    let ui = reg.family(UI_FAMILY).unwrap();
    (reg, TextStyle::new(ui, 400, 20.0))
}

fn lay(reg: &FontRegistry, text: &str, style: &TextStyle) -> Layout {
    LayoutContext::new().layout(reg, text, style)
}

fn advance(reg: &FontRegistry, style: &TextStyle, c: char) -> f32 {
    let r = reg.resolve(style.family, style.weight).unwrap();
    let font = reg.instance(r).unwrap();
    let gid = font.charmap().map_unicode(c).unwrap();
    let upem = font.units_per_em();
    let shaper = harfrust::ShaperFont::new(&font).with_scale(i32::from(upem));
    shaper.glyph_h_advance(gid) as f32 * style.size / f32::from(upem)
}

fn line_texts<'a>(l: &Layout, text: &'a str) -> Vec<&'a str> {
    l.lines().iter().map(|ln| &text[ln.text.clone()]).collect()
}

#[test]
fn builtin_families_resolve() {
    let reg = FontRegistry::with_builtin();
    assert!(reg.family(UI_FAMILY).is_some());
    assert!(reg.family("exo 2").is_some());
    assert_eq!(reg.family(HEADING_FAMILY), reg.family("EXO 2"));
    assert!(reg.family("Nope").is_none());
    assert_eq!(
        reg.fallback(),
        &[
            reg.family(UI_FAMILY).unwrap(),
            reg.family(FALLBACK_FAMILY).unwrap(),
            reg.family(CJK_FAMILY).unwrap(),
            reg.family(INTER_FAMILY).unwrap(),
            reg.family(SYMBOLS_FAMILY).unwrap(),
            reg.family(SYMBOLS_2_FAMILY).unwrap(),
        ]
    );
    assert!(FontRegistry::new().family(UI_FAMILY).is_none());
}

#[test]
fn latin_and_cyrillic_have_glyphs() {
    let (reg, style) = setup();
    let l = lay(&reg, "Hello Привет", &style);
    assert_eq!(l.glyphs().len(), 12);
    assert!(l.glyphs().iter().all(|g| g.glyph_id != 0));
    let ui = reg.resolve(style.family, 400).unwrap().font;
    assert!(l.glyphs().iter().all(|g| g.font == ui));
}

#[test]
fn chinese_and_japanese_fall_back_to_the_cjk_font_and_latin_stays_onest() {
    let (reg, mut style) = setup();
    // Simplified Chinese (GB2312), Japanese kanji outside GB2312 (JIS X 0208), kana and
    // full-width punctuation (ADR-0315).
    let text = "设置 Aa 千本桜 はつね、ミク。";
    let ui = reg.resolve(style.family, 400).unwrap().font;
    let cjk_family = reg.family(CJK_FAMILY).unwrap();
    let cjk = reg.resolve(cjk_family, 400).unwrap().font;
    let l = lay(&reg, text, &style);
    assert!(
        l.glyphs().iter().all(|g| g.glyph_id != 0),
        "a character has no glyph"
    );
    let fonts: Vec<_> = l.glyphs().iter().map(|g| g.font).collect();
    assert!(fonts[..2].iter().all(|&f| f == cjk));
    assert_eq!(fonts[3..5], [ui, ui], "Latin is drawn by Onest");
    assert!(fonts[6..].iter().all(|&f| f == cjk));
    // The CJK font follows the weight like Onest: its `wght` axis is 100..=900.
    assert!(reg.is_weight_variable(cjk));
    style.weight = 700;
    let bold = lay(&reg, text, &style);
    assert!(
        bold.glyphs()
            .iter()
            .filter(|g| g.font == cjk)
            .all(|g| g.weight == 700)
    );
    // Heading text falls back the same way.
    let exo = reg.family(HEADING_FAMILY).unwrap();
    let heading = lay(&reg, "常规 General", &TextStyle::new(exo, 700, 20.0));
    assert!(
        heading.glyphs()[..2]
            .iter()
            .all(|g| g.font == cjk && g.glyph_id != 0)
    );
}

#[test]
fn song_collection_and_skin_symbols_have_glyphs() {
    let (reg, style) = setup();
    let heading = TextStyle::new(reg.family(HEADING_FAMILY).unwrap(), 700, 24.0);
    for face in [&style, &heading] {
        for text in [
            "Ryu☆ feat.Mayumi Morinaga",
            "夏☆サマー",
            "-★- 收藏檔",
            "λ♂♭♪♡→∞◆✿",
            "⌜ ❮皮肤❯ ⌟",
        ] {
            let layout = lay(&reg, text, face);
            assert_eq!(layout.glyphs().len(), text.chars().count(), "{text}");
            assert!(layout.glyphs().iter().all(|g| g.glyph_id != 0), "{text}");
        }
    }
    // Check the entire symbol subsets and the existing fallback precedence.
    for (text, family) in [
        ("☆★", CJK_FAMILY),
        ("❤", INTER_FAMILY),
        ("⌜⌝⌞⌟", SYMBOLS_FAMILY),
        ("❨❩❪❫❬❭❮❯❰❱❲❳❴❵", SYMBOLS_2_FAMILY),
    ] {
        let font = reg
            .resolve(reg.family(family).unwrap(), style.weight)
            .unwrap()
            .font;
        let layout = lay(&reg, text, &style);
        assert_eq!(layout.glyphs().len(), text.chars().count());
        for glyph in layout.glyphs() {
            assert_eq!(glyph.font, font, "{text}");
            assert_ne!(glyph.glyph_id, 0);
            let key = slam_text::GlyphKey::of(glyph);
            assert!(slam_text::generate_glyph(&reg, key).unwrap().is_some());
        }
    }
}

#[test]
fn variable_weight_changes_advances_and_clamps() {
    let (reg, mut style) = setup();
    let w400 = lay(&reg, "Hello world", &style).width();
    style.weight = 700;
    let l700 = lay(&reg, "Hello world", &style);
    assert!(l700.width() > w400 + 1.0, "{} vs {w400}", l700.width());
    assert_eq!(l700.glyphs()[0].weight, 700);
    // Onest wght axis is 100..=900, Nunito Sans 200..=1000, Exo 2 100..=900.
    assert_eq!(reg.resolve(style.family, 50).unwrap().weight, 100);
    assert_eq!(reg.resolve(style.family, 2000).unwrap().weight, 900);
    let nunito = reg.family(FALLBACK_FAMILY).unwrap();
    assert_eq!(reg.resolve(nunito, 50).unwrap().weight, 200);
    assert_eq!(reg.resolve(nunito, 2000).unwrap().weight, 1000);
    let exo = reg.family(HEADING_FAMILY).unwrap();
    assert_eq!(reg.resolve(exo, 50).unwrap().weight, 100);
    assert_eq!(reg.resolve(exo, 1000).unwrap().weight, 900);
}

#[test]
fn width_axis_narrows_text_and_clamps() {
    let (reg, mut style) = setup();
    // Onest has no wdth axis; Nunito Sans has.
    style.family = reg.family(FALLBACK_FAMILY).unwrap();
    let normal = lay(&reg, "Visual effects", &style);
    assert_eq!(normal.glyphs()[0].width, 100);
    style.width = 75;
    let narrow = lay(&reg, "Visual effects", &style);
    assert_eq!(narrow.glyphs()[0].width, 75);
    assert!(
        narrow.width() < normal.width() * 0.95,
        "{} vs {}",
        narrow.width(),
        normal.width()
    );
    // Nunito Sans's wdth axis is 75..=125; Exo 2 has none and ignores the width.
    assert_eq!(reg.resolve_width(style.family, 400, 10).unwrap().width, 75);
    assert_eq!(
        reg.resolve_width(style.family, 400, 500).unwrap().width,
        125
    );
    let exo = reg.family(HEADING_FAMILY).unwrap();
    assert_eq!(reg.resolve_width(exo, 400, 75).unwrap().width, 100);
    let mut heading = TextStyle::new(exo, 400, 20.0);
    let wide = lay(&reg, "Visual effects", &heading).width();
    heading.width = 75;
    assert_eq!(lay(&reg, "Visual effects", &heading).width(), wide);
}

#[test]
fn switching_width_back_and_forth_does_not_allocate_once_warm() {
    let (reg, mut style) = setup();
    style.family = reg.family(FALLBACK_FAMILY).unwrap();
    let mut ctx = LayoutContext::new();
    let mut out = Layout::new();
    for width in [100, 80] {
        style.width = width;
        ctx.layout_into(&reg, "Volume overlay", &style, &mut out);
    }
    let (_, stats) = count_allocs(|| {
        for width in [100, 80, 100, 80] {
            style.width = width;
            ctx.layout_into(&reg, "Volume overlay", &style, &mut out);
        }
    });
    assert_eq!(stats.total(), 0, "{stats}");
}

#[test]
fn width_is_sum_of_advances_and_kerning_applies() {
    let (reg, style) = setup();
    let l = lay(&reg, "llll", &style);
    let expected = 4.0 * advance(&reg, &style, 'l');
    assert!((l.width() - expected).abs() < 1e-3);
    assert!((l.lines()[0].width - expected).abs() < 1e-3);

    let av = lay(&reg, "AV", &style).width();
    let sum = advance(&reg, &style, 'A') + advance(&reg, &style, 'V');
    assert!(av < sum - 0.1, "AV {av} should be kerned below {sum}");
}

#[test]
fn vertical_metrics() {
    let (reg, mut style) = setup();
    let one = lay(&reg, "a", &style);
    let two = lay(&reg, "a\nb", &style);
    let adv = one.height();
    assert!(adv > style.size * 0.9 && adv < style.size * 2.0);
    assert!((two.height() - 2.0 * adv).abs() < 1e-3);
    assert!((two.lines()[1].baseline - two.lines()[0].baseline - adv).abs() < 1e-3);
    assert!(one.lines()[0].baseline > 0.0 && one.lines()[0].baseline < adv);
    assert_eq!(one.glyphs()[0].y, one.lines()[0].baseline);

    style.line_height = 2.0;
    let tall = lay(&reg, "a", &style);
    assert!((tall.height() - 2.0 * adv).abs() < 1e-3);
    // Half-leading: baseline moves down by half of the extra leading.
    let shift = tall.lines()[0].baseline - one.lines()[0].baseline;
    assert!((shift - adv * 0.5).abs() < 1e-3);
}

#[test]
fn wraps_at_spaces_and_trims_trailing_space() {
    let (reg, mut style) = setup();
    let text = "aaaa aaaa aaaa";
    let word = lay(&reg, "aaaa", &style).width();
    let space = advance(&reg, &style, ' ');
    style.max_width = Some(word * 2.0 + space + 1.0);
    let l = lay(&reg, text, &style);
    assert_eq!(line_texts(&l, text), ["aaaa aaaa ", "aaaa"]);
    let first = &l.lines()[0];
    assert!((first.width - (word * 2.0 + space)).abs() < 0.5);
    // Trailing space is part of the glyphs but not of the width.
    assert_eq!(first.glyphs.len(), 10);
    assert!(l.width() <= style.max_width.unwrap());

    style.max_width = Some(word + 0.5);
    let l = lay(&reg, text, &style);
    assert_eq!(l.lines().len(), 3);
    assert!(l.lines().iter().all(|ln| ln.width <= word + 0.5));
}

#[test]
fn long_word_breaks_by_clusters() {
    let (reg, mut style) = setup();
    let text = "abcdefghijkl";
    let full = lay(&reg, text, &style).width();
    style.max_width = Some(full / 3.0);
    let l = lay(&reg, text, &style);
    assert!(l.lines().len() >= 3);
    let joined: String = line_texts(&l, text).concat();
    assert_eq!(joined, text);
    assert!(l.lines().iter().all(|ln| ln.width <= full / 3.0 + 1e-3));
    assert_eq!(l.glyphs().len(), text.len());
}

#[test]
fn zero_and_tiny_max_width_terminate() {
    let (reg, mut style) = setup();
    for w in [0.0, 0.001, 1.0] {
        style.max_width = Some(w);
        let l = lay(&reg, "abc def", &style);
        let glyphs: usize = l.lines().iter().map(|ln| ln.glyphs.len()).sum();
        assert_eq!(glyphs, l.glyphs().len());
        assert_eq!(l.glyphs().len(), 7);
        assert!(l.lines().len() >= 3 && l.lines().len() <= 7);
    }
}

#[test]
fn newlines_empty_and_trailing() {
    let (reg, style) = setup();
    let empty = lay(&reg, "", &style);
    assert_eq!(empty.lines().len(), 1);
    assert!(empty.glyphs().is_empty());
    assert!(empty.height() > 0.0);
    assert_eq!(empty.width(), 0.0);

    for text in ["a\nb", "a\r\nb", "a\u{2028}b"] {
        let l = lay(&reg, text, &style);
        assert_eq!(l.lines().len(), 2, "{text:?}");
        assert_eq!(l.glyphs().len(), 2, "{text:?}");
        assert_eq!(line_texts(&l, text), ["a", "b"]);
    }

    let t = lay(&reg, "a\n", &style);
    assert_eq!(t.lines().len(), 2);
    assert_eq!(t.glyphs().len(), 1);
    assert!(t.lines()[1].glyphs.is_empty());

    let blank = lay(&reg, "a\n\nb", &style);
    assert_eq!(blank.lines().len(), 3);
    assert!(blank.lines()[1].glyphs.is_empty());
    assert_eq!(lay(&reg, "\r\n", &style).lines().len(), 2);
}

#[test]
fn alignment_offsets() {
    let (reg, mut style) = setup();
    let text = "aaaa\naa";
    style.max_width = Some(200.0);
    let left = lay(&reg, text, &style);
    style.align = Align::Center;
    let center = lay(&reg, text, &style);
    style.align = Align::Right;
    let right = lay(&reg, text, &style);
    for (i, ln) in left.lines().iter().enumerate() {
        let first = ln.glyphs.start;
        assert_eq!(left.glyphs()[first].x, 0.0);
        let free = 200.0 - ln.width;
        assert!((center.glyphs()[first].x - free / 2.0).abs() < 1e-3);
        assert!((right.glyphs()[first].x - free).abs() < 1e-3);
        assert_eq!(left.lines()[i].width, center.lines()[i].width);
    }
    // Without max_width the widest line is the reference.
    style.max_width = None;
    style.align = Align::Right;
    let r = lay(&reg, text, &style);
    let widest = r.lines()[0].width;
    assert!((r.glyphs()[r.lines()[0].glyphs.start].x).abs() < 1e-3);
    let short = &r.lines()[1];
    assert!((r.glyphs()[short.glyphs.start].x - (widest - short.width)).abs() < 1e-3);
}

#[test]
fn fallback_uses_second_family_and_notdef_from_primary() {
    let mut reg = FontRegistry::with_builtin();
    let ui = reg.family(FALLBACK_FAMILY).unwrap();
    let exo = reg.family(HEADING_FAMILY).unwrap();
    let ui_font = reg.resolve(ui, 400).unwrap().font;
    let exo_font = reg.resolve(exo, 400).unwrap().font;
    // U+0181 is only in Nunito Sans, U+04A6 only in Exo 2.
    reg.set_fallback(&[ui]);
    let style = TextStyle::new(exo, 400, 20.0);
    let l = lay(&reg, "a\u{181}b", &style);
    let fonts: Vec<_> = l.glyphs().iter().map(|g| g.font).collect();
    assert_eq!(fonts, [exo_font, ui_font, exo_font]);
    assert!(l.glyphs().iter().all(|g| g.glyph_id != 0));

    reg.set_fallback(&[exo]);
    let style = TextStyle::new(ui, 400, 20.0);
    let l = lay(&reg, "a\u{4A6}b", &style);
    assert_eq!(l.glyphs()[1].font, exo_font);

    // Missing everywhere: notdef from the primary font.
    let l = lay(&reg, "a\u{4E2D}b", &style);
    assert_eq!(l.glyphs()[1].font, ui_font);
    assert_eq!(l.glyphs()[1].glyph_id, 0);

    // Spaces stay in the current run.
    reg.set_fallback(&[ui]);
    let style = TextStyle::new(exo, 400, 20.0);
    let l = lay(&reg, "\u{181} \u{181}", &style);
    assert!(l.glyphs().iter().all(|g| g.font == ui_font));
}

#[test]
fn garbage_bytes_are_errors() {
    let mut reg = FontRegistry::new();
    assert_eq!(reg.add_font(Vec::new()), Err(FontError::InvalidFont));
    assert_eq!(reg.add_font(vec![0u8; 100]), Err(FontError::InvalidFont));
    let mut x = 12345u32;
    let junk: Vec<u8> = (0..4096)
        .map(|_| {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            (x >> 24) as u8
        })
        .collect();
    assert!(reg.add_font(junk).is_err());
    // Truncated real font.
    let full = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/exo2/Exo2-VariableFont.ttf"
    ))
    .unwrap();
    assert!(reg.add_font(full[..200].to_vec()).is_err());
    assert!(reg.family(HEADING_FAMILY).is_none());
    // A valid font added at runtime is found by its name table family.
    let ids = reg.add_font(full).unwrap();
    assert_eq!(ids.len(), 1);
    assert_eq!(reg.family_name(reg.family("exo 2").unwrap()), Some("Exo 2"));
}

#[test]
fn weight_matching_rules() {
    assert_eq!(match_weight(400, &[300, 500, 700]), Some(1));
    assert_eq!(match_weight(500, &[300, 400, 700]), Some(1));
    assert_eq!(match_weight(300, &[400, 700]), Some(0));
    assert_eq!(match_weight(600, &[300, 400, 500]), Some(2));
    assert_eq!(match_weight(400, &[]), None);
}

#[test]
fn warm_relayout_does_not_allocate() {
    let (reg, mut style) = setup();
    let mut ctx = LayoutContext::new();
    let mut out = Layout::new();
    style.max_width = Some(120.0);
    let long = "The quick brown fox jumps over the lazy dog. Привет, мир!\nSecond line AV";
    // The first use of each (font, script) pair builds a shape plan; warm up
    // the scripts used below (Latin, Cyrillic, digits).
    for text in [long, "12:34 1234"] {
        ctx.layout_into(&reg, text, &style, &mut out);
        ctx.layout_into(&reg, text, &style, &mut out);
    }

    let (_, stats) = count_allocs(|| ctx.layout_into(&reg, long, &style, &mut out));
    assert_eq!(stats.total(), 0, "same text: {stats}");
    let (_, stats) = count_allocs(|| ctx.layout_into(&reg, "The quick brown", &style, &mut out));
    assert_eq!(stats.total(), 0, "shorter text: {stats}");
    let (_, stats) = count_allocs(|| ctx.layout_into(&reg, "12:34 1234", &style, &mut out));
    assert_eq!(stats.total(), 0, "digits: {stats}");
}

#[test]
fn ui_font_falls_back_to_nunito_sans_for_missing_glyphs() {
    let (reg, style) = setup();
    let nunito = reg.family(FALLBACK_FAMILY).unwrap();
    let nunito_font = reg.resolve(nunito, 400).unwrap().font;
    let onest_font = reg.resolve(style.family, 400).unwrap().font;
    // Onest has no U+221E; Nunito Sans has.
    let l = lay(&reg, "a\u{221E}Ж", &style);
    let fonts: Vec<_> = l.glyphs().iter().map(|g| g.font).collect();
    assert_eq!(fonts, [onest_font, nunito_font, onest_font]);
    assert!(l.glyphs().iter().all(|g| g.glyph_id != 0));
}

const LONG: &str = "The quick brown fox jumps over the lazy dog and keeps running far away";

fn ends_with_ellipsis(reg: &FontRegistry, style: &TextStyle, l: &Layout, line: usize) -> bool {
    let line = &l.lines()[line];
    let ell = reg
        .instance(reg.resolve(style.family, style.weight).unwrap())
        .unwrap();
    let gid = ell.charmap().map_unicode('\u{2026}').unwrap();
    l.glyphs()[line.glyphs.clone()]
        .last()
        .is_some_and(|g| g.glyph_id == gid.to_u32() as u16)
}

#[test]
fn ellipsis_fitting_text_is_unchanged() {
    let (reg, mut style) = setup();
    let plain = lay(&reg, "Short", &style);
    style.max_width = Some(300.0);
    let style = style.with_ellipsis(1);
    let l = lay(&reg, "Short", &style);
    assert_eq!(l.glyphs().len(), plain.glyphs().len());
    assert_eq!(l.lines().len(), 1);
    assert!(!ends_with_ellipsis(&reg, &style, &l, 0));
}

#[test]
fn ellipsis_cuts_single_line_to_width() {
    let (reg, mut style) = setup();
    style.max_width = Some(150.0);
    let style = style.with_ellipsis(1);
    let l = lay(&reg, LONG, &style);
    assert_eq!(l.lines().len(), 1);
    assert!(l.lines()[0].width <= 150.0 + 0.01, "{}", l.lines()[0].width);
    assert!(l.lines()[0].width > 100.0);
    assert!(ends_with_ellipsis(&reg, &style, &l, 0));
}

#[test]
fn ellipsis_on_second_line_of_wrapped_text() {
    let (reg, mut style) = setup();
    style.max_width = Some(150.0);
    let style = style.with_ellipsis(2);
    let l = lay(&reg, LONG, &style);
    assert_eq!(l.lines().len(), 2);
    assert!(!ends_with_ellipsis(&reg, &style, &l, 0));
    assert!(ends_with_ellipsis(&reg, &style, &l, 1));
    assert!(l.lines().iter().all(|ln| ln.width <= 150.0 + 0.01));
    // Text that fits in two lines is not marked.
    let l = lay(&reg, "The quick brown fox", &style);
    assert_eq!(l.lines().len(), 2);
    assert!(!ends_with_ellipsis(&reg, &style, &l, 1));
}

#[test]
fn ellipsis_marks_dropped_paragraphs() {
    let (reg, mut style) = setup();
    style.max_width = Some(300.0);
    let style = style.with_ellipsis(1);
    let l = lay(&reg, "First\nSecond", &style);
    assert_eq!(l.lines().len(), 1);
    assert!(ends_with_ellipsis(&reg, &style, &l, 0));
}

#[test]
fn ellipsis_very_narrow_width_does_not_panic() {
    let (reg, mut style) = setup();
    let ell_w = {
        style.max_width = Some(1000.0);
        let l = lay(&reg, "a", &style.with_ellipsis(1));
        l.width()
    };
    assert!(ell_w > 0.0);
    for w in [0.0, 1.0, 5.0, 12.0, 20.0] {
        style.max_width = Some(w);
        for lines in [1, 2] {
            let l = lay(&reg, LONG, &style.with_ellipsis(lines));
            assert!(l.lines().len() <= lines as usize);
            // The last line honours the width; earlier lines keep at least one cluster.
            assert!(l.lines().last().unwrap().width <= w + 0.01, "w={w}");
        }
    }
    style.max_width = Some(0.5);
    let l = lay(&reg, LONG, &style.with_ellipsis(1));
    assert!(l.glyphs().is_empty());
}

#[test]
fn warm_ellipsis_relayout_does_not_allocate() {
    let (reg, mut style) = setup();
    style.max_width = Some(150.0);
    let style = style.with_ellipsis(2);
    let mut ctx = LayoutContext::new();
    let mut out = Layout::new();
    for _ in 0..2 {
        ctx.layout_into(&reg, LONG, &style, &mut out);
    }
    let (_, stats) = count_allocs(|| ctx.layout_into(&reg, LONG, &style, &mut out));
    assert_eq!(stats.total(), 0, "{stats}");
    let (_, stats) = count_allocs(|| ctx.layout_into(&reg, "Short", &style, &mut out));
    assert_eq!(stats.total(), 0, "{stats}");
}

#[test]
fn heading_tracking_spaces_clusters_without_shifting_the_next_line() {
    let (registry, style) = setup();
    let text = "VOLUME\nГРОМКОСТЬ";
    let mut layout = lay(&registry, text, &style);
    let before = layout.clone();
    let (_, allocs) = count_allocs(|| layout.track_heading(text, 1.4));
    assert_eq!(allocs.total(), 0);
    for line in layout.lines() {
        let start = line.glyphs.start;
        assert_eq!(layout.glyphs()[start].x, before.glyphs()[start].x);
        let last = line.glyphs.end - 1;
        let delta = layout.glyphs()[last].x - before.glyphs()[last].x;
        assert!((delta - 1.4 * (last - start) as f32).abs() < 0.001);
    }
    assert!((layout.width() - layout.lines()[1].width).abs() < 0.001);
}

#[test]
fn heading_tracking_excludes_trailing_spaces() {
    let (registry, style) = setup();
    for text in ["A  ", "   ", "", "Я  "] {
        let mut layout = lay(&registry, text, &style);
        let width = layout.width();
        layout.track_heading(text, 1.4);
        assert_eq!(layout.width(), width);
    }
}
