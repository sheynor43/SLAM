use serde_json::{Value, json};
use slam_ui::hud_layout::Anchor;

use super::*;

fn element(class: &str, properties: Value) -> LayoutElement {
    let kind = ComponentKind::Unknown(format!("osu.Game.Some.{class}"));
    let mut e = LayoutElement::new(kind, Anchor::TopLeft, [0.0, 0.0]);
    e.properties = properties.as_object().unwrap().clone();
    e
}

const FRAME: InfoFrame = InfoFrame {
    scale: 1.5,
    own_scale: 1.0,
    screen: 1366.0,
    pivot: 0.0,
    health: 1.0,
    keys: [KeyNow {
        label: "",
        count: 0,
        held: false,
    }; KEYS],
    key_count: 3,
    rolled: (0, 1.0),
    animations: true,
    last: 0.0,
    playing: true,
};

pub(super) fn info_labels() -> InfoLabels {
    InfoLabels {
        judgements: ["GREAT", "OK", "MEH", "MISS"].map(String::from),
        score: "SCORE".into(),
        accuracy: "ACCURACY".into(),
        combo: "COMBO".into(),
        clicks: ["clicks", "/sec"].map(String::from),
        longest_combo: ["longest", "combo"].map(String::from),
        black_box: "Big Black Box".into(),
        default_text: "Circles!".into(),
    }
}

struct Bench {
    context: LayoutContext,
    registry: FontRegistry,
    texts: BeatmapTexts,
}

impl Bench {
    fn new() -> Bench {
        let mut texts = BeatmapTexts {
            info: info_labels(),
            ..BeatmapTexts::default()
        };
        texts.labels[5] = "Title".into();
        texts.values[5] = "Song".into();
        texts.values[6] = "Band".into();
        Bench {
            context: LayoutContext::new(),
            registry: FontRegistry::with_builtin(),
            texts,
        }
    }

    fn info(&mut self, e: &LayoutElement) -> InfoElement {
        InfoElement::new(e, &self.texts, &mut self.context, &self.registry).unwrap()
    }

    fn update(&mut self, info: &mut InfoElement, values: &HudValues, time: f64) {
        info.update(
            &mut self.context,
            &self.registry,
            values,
            time,
            FRAME,
            (0.25, [61_000.0, 5_000.0]),
        );
    }
}

fn shown(info: &InfoElement) -> Vec<&str> {
    info.runs
        .iter()
        .enumerate()
        .filter(|(i, _)| match info.kind {
            Kind::Rank { .. } => info.rank_pose(*i).is_some(),
            _ => true,
        })
        .map(|(_, r)| r.fixed_text.as_deref().unwrap_or_else(|| r.text.as_str()))
        .collect()
}

#[test]
fn templates_take_labels_values_and_named_attributes() {
    let texts = Bench::new().texts;
    let fill = |template: &str| fill_template(template, 5, &texts);
    assert_eq!(fill("{Label}: {Value}"), "Title: Song");
    assert_eq!(fill("{Artist} - {Title}"), "Band - Song");
    // Anything else stays as written.
    assert_eq!(fill("{Nope} {Value} {"), "{Nope} Song {");
    assert_eq!(fill("{{Value}}"), "{Song}");
}

#[test]
fn only_star_and_pp_texts_need_a_rating() {
    let needs = |properties| needs_rating(&[element("BeatmapAttributeText", properties)]);
    assert!(needs(json!({})), "the star rating is the default");
    assert!(!needs(json!({"attribute": 5, "template": "{Value}"})));
    assert!(needs(
        json!({"attribute": 5, "template": "{Value} {MaxPP}"})
    ));
    assert!(!needs(json!({"attribute": 4, "template": "{Title}"})));
}

#[test]
fn a_text_has_lazers_line_height_and_letters() {
    let mut bench = Bench::new();
    let e = element("TextElement", json!({"text": "Ok", "font": 1}));
    let mut info = bench.info(&e);
    bench.update(&mut info, &HudValues::default(), 0.0);
    assert_eq!(info.size()[1], 40.0);
    assert!(info.size()[0] > 10.0);
    // The baseline sits where lazer's does whatever the stand-in's line is.
    let run = &info.runs[0];
    let baseline = run.position()[1] + run.layout.lines()[0].baseline;
    assert!((baseline - 0.84 * 40.0 * 1.5).abs() < 1e-3, "{baseline}");
}

#[test]
fn both_judgement_styles_warm_the_localised_glyphs_in_order() {
    let mut bench = Bench::new();
    bench.texts.info.judgements = ["优", "良", "可", "失误"].map(String::from);
    for (class, stride, start) in [
        ("JudgementCounterDisplay", 2, 1),
        ("ArgonJudgementCounterDisplay", 3, 0),
    ] {
        let info = bench.info(&element(class, json!({})));
        for (i, expected) in bench.texts.info.judgements.iter().enumerate() {
            let run = &info.runs[start + i * stride];
            assert_eq!(run.fixed_text.as_ref(), Some(expected));
            let glyphs = run.warm.glyphs();
            assert_eq!(glyphs.len(), expected.chars().count());
            assert!(glyphs.iter().all(|g| g.glyph_id != 0), "{class} {expected}");
        }
    }
}

#[test]
fn judgement_counts_stand_a_cell_and_a_gap_apart() {
    let mut bench = Bench::new();
    let e = element(
        "JudgementCounterDisplay",
        json!({"show_judgement_names": false}),
    );
    let mut info = bench.info(&e);
    let values = HudValues {
        counts: [2, 2, 0, 0],
        ..HudValues::default()
    };
    bench.update(&mut info, &values, 0.0);
    assert_eq!(shown(&info), ["2", "2", "0", "0"]);
    // On lazer's own picture the counts are 26.3 lazer pixels apart.
    let step = info.runs[1].at[0] - info.runs[0].at[0];
    assert!((step - 26.32).abs() < 0.05, "{step}");
    assert_eq!(info.texts().count(), 4);

    let e = element(
        "JudgementCounterDisplay",
        json!({"mode": 3, "show_max_judgement": false}),
    );
    let mut misses = bench.info(&e);
    bench.update(&mut misses, &values, 0.0);
    // The misses and their name.
    assert_eq!(misses.texts().count(), 2);
}

#[test]
fn a_rank_stays_a_while_and_a_fail_shows_at_once() {
    let mut bench = Bench::new();
    let mut info = bench.info(&element("DefaultRankDisplay", json!({})));
    assert_eq!(info.runs.len(), 2);
    let rank = |rank| HudValues {
        rank,
        ..HudValues::default()
    };
    bench.update(&mut info, &rank(ScoreRank::X), 0.0);
    assert_eq!(shown(&info), ["SS"]);
    assert_eq!(info.size(), [70.0, 35.0]);
    bench.update(&mut info, &rank(ScoreRank::A), 1000.0);
    assert_eq!(shown(&info), ["SS"]);
    bench.update(&mut info, &rank(ScoreRank::A), 1500.0);
    // The one before grows and fades over it.
    assert_eq!(shown(&info), ["A", "SS"]);
    bench.update(&mut info, &rank(ScoreRank::A), 1800.0);
    let [(grown_in, alpha_in), (grown, alpha)] = [0, 1].map(|i| info.rank_pose(i).unwrap());
    assert_eq!(grown_in, 1.0);
    assert!(alpha_in > 0.9 && alpha < 0.1 && (1.5..1.8).contains(&grown));
    bench.update(&mut info, &rank(ScoreRank::A), 2100.0);
    assert_eq!(shown(&info), ["A"]);
    bench.update(&mut info, &rank(ScoreRank::F), 2150.0);
    assert_eq!(shown(&info), ["F", "A"]);
    // A new attempt does not start with the last one's.
    info.restart();
    bench.update(&mut info, &rank(ScoreRank::X), 2200.0);
    assert_eq!(shown(&info), ["SS"]);
    // The last object's rank does not wait.
    let last = HudValues {
        completed: true,
        ..rank(ScoreRank::A)
    };
    bench.update(&mut info, &last, 2300.0);
    assert_eq!(shown(&info), ["A", "SS"]);
}

#[test]
fn counters_show_whole_numbers_with_their_unit() {
    let mut bench = Bench::new();
    let values = HudValues {
        unstable_rate: Some(98.6),
        bpm: 179.7,
        clicks_per_second: 12,
        ..HudValues::default()
    };
    let rate = LayoutElement::new(ComponentKind::UnstableRate, Anchor::TopLeft, [0.0, 0.0]);
    for (e, wanted) in [
        (rate, vec!["99", "UR"]),
        (element("BPMCounter", json!({})), vec!["180", "BPM"]),
        (
            element("ClicksPerSecondCounter", json!({})),
            vec!["12", "clicks", "/sec"],
        ),
    ] {
        let mut info = bench.info(&e);
        bench.update(&mut info, &values, 0.0);
        assert_eq!(shown(&info), wanted);
        assert_eq!(info.size()[1], 16.0);
    }
}

#[test]
fn argons_progress_is_a_bar_of_the_screens_width() {
    let mut bench = Bench::new();
    let mut e = LayoutElement::new(ComponentKind::SongProgress, Anchor::TopLeft, [0.0, 0.0]);
    let not_argon = InfoElement::new(&e, &bench.texts, &mut bench.context, &bench.registry);
    assert!(not_argon.is_none(), "the pie draws itself");
    e.properties = json!({"style": "argon", "lazer_width": 0.5, "show_time": false})
        .as_object()
        .unwrap()
        .clone();
    let mut info = bench.info(&e);
    bench.update(&mut info, &HudValues::default(), 0.0);
    // The times' room is there although they are hidden: at a scale of 1.5 around them they
    // take 1.25 of it.
    let times = 18.0 * 1.25 / 1.5;
    assert_eq!(info.size(), [683.0, 20.0 + times]);
    assert_eq!(info.progress, 0.25);
    assert_eq!(info.texts().count(), 0);
    e.properties.insert("show_time".into(), true.into());
    let mut info = bench.info(&e);
    bench.update(&mut info, &HudValues::default(), 0.0);
    assert_eq!(shown(&info), ["1:01", "0:05"]);
}

#[test]
fn colours_and_sizes_come_from_lazers_settings() {
    let mut bench = Bench::new();
    let e = element(
        "BoxElement",
        json!({"accent_colour": "#FF000080", "lazer_width": 100.0, "lazer_height": 0.0}),
    );
    let info = bench.info(&e);
    let Kind::Box { size, colour, .. } = info.kind else {
        panic!("not a box")
    };
    assert_eq!(size, [100.0, 80.0]);
    assert_eq!((colour.r, colour.g), (1.0, 0.0));
    assert!((colour.a - 0.502).abs() < 0.001);
    assert!(
        InfoElement::new(
            &element("SpectatorList", json!({})),
            &bench.texts,
            &mut bench.context,
            &bench.registry
        )
        .is_none()
    );
}

#[test]
fn numbers_round_as_dotnet_shows_them() {
    // 117 BPM with Double Time.
    let bpm = 60_000.0 / 512.820512820513 * 1.5;
    assert!(bpm < 175.5);
    assert_eq!(round_shown(bpm), 176.0);
    assert_eq!(round_shown(175.4), 175.0);
    assert_eq!(round_shown(0.0), 0.0);
}

#[test]
fn clock_texts_round_down_before_the_start_too() {
    let text = |ms| clock_text(ms).as_str().to_owned();
    assert_eq!(text(61_999.0), "1:01");
    assert_eq!(text(-500.0), "-0:01");
    assert_eq!(text(-1500.0), "-0:02");
}

#[test]
fn wild_properties_stay_finite_and_short() {
    let mut bench = Bench::new();
    let mut e = element(
        "BoxElement",
        json!({"lazer_width": 3e38, "lazer_height": -5}),
    );
    let mut info = bench.info(&e);
    bench.update(&mut info, &HudValues::default(), 0.0);
    assert_eq!(info.size(), [1e5, 80.0]);
    e = element("TextElement", json!({"text": "я".repeat(5000)}));
    let info = bench.info(&e);
    assert_eq!(
        info.runs[0].fixed_text.as_ref().unwrap().chars().count(),
        MAX_TEXT
    );
    // A window of no size lays nothing out.
    let mut info = bench.info(&element("BPMCounter", json!({})));
    let (context, registry) = (&mut bench.context, &bench.registry);
    let still = (0.0, [0.0, 0.0]);
    let nothing = InfoFrame {
        scale: 0.0,
        own_scale: 1.0,
        screen: f32::NAN,
        ..FRAME
    };
    info.update(
        context,
        registry,
        &HudValues::default(),
        0.0,
        nothing,
        still,
    );
    assert_eq!(info.size(), [0.0, 0.0]);
}

#[test]
fn argons_bar_lies_where_lazers_picture_shows_it() {
    // A skin's bar 14.8582 above the top at a scale of 0.73176277, on lazer's own picture at
    // 1080p and an interface scale of 0.8: 8 to 16 pixels from the top.
    let mut bench = Bench::new();
    let mut e = LayoutElement::new(ComponentKind::SongProgress, Anchor::TopCentre, [0.0, 0.0]);
    e.properties = json!({"style": "argon", "show_time": false})
        .as_object()
        .unwrap()
        .clone();
    let mut info = bench.info(&e);
    let frame = InfoFrame {
        scale: 1.125,
        own_scale: 0.731_762_77,
        screen: 1706.7,
        ..FRAME
    };
    let still = (0.0, [0.0, 0.0]);
    let (context, registry) = (&mut bench.context, &bench.registry);
    info.update(context, registry, &HudValues::default(), 0.0, frame, still);
    let bottom = (-14.858_2 + info.size()[1] * frame.own_scale) * frame.scale;
    assert!((bottom - 16.1).abs() < 0.2, "{bottom}");
}

#[test]
fn the_players_font_takes_the_place_of_the_stand_in_at_the_same_height() {
    let mut bench = Bench::new();
    let own = bench.info(&element("BPMCounter", json!({})));
    let chosen = bench.info(&element("BPMCounter", json!({"font_family": "Exo 2"})));
    let unknown = bench.info(&element("BPMCounter", json!({"font_family": "Mine"})));
    assert_eq!(unknown.runs[0].font, HudFont::Michroma);
    assert_eq!(own.runs[0].font, HudFont::Michroma);
    assert_eq!(chosen.runs[0].font, HudFont::Exo2);
    for info in [own, chosen] {
        let run = &info.runs[0];
        let family = bench.registry.family(run.font.family()).unwrap();
        let capitals = bench.registry.cap_height(family).unwrap() * run.em;
        assert!((capitals - 0.69).abs() < 1e-4, "{capitals}");
    }
}

#[test]
fn the_longest_combo_has_its_name_in_two_lines() {
    let mut bench = Bench::new();
    let mut info = bench.info(&element("LongestComboCounter", json!({})));
    let values = HudValues {
        combo: 3,
        max_combo: 1204,
        ..HudValues::default()
    };
    bench.update(&mut info, &values, 0.0);
    assert_eq!(shown(&info)[0], "1204x");
    let [number, longest, combo] = [0, 1, 2].map(|i| info.runs[i].at);
    assert_eq!(longest[0], number[0] + info.runs[0].width() + UNIT_GAP);
    assert_eq!([longest[1], combo[1], info.size()[1]], [1.0, 9.0, 20.0]);
}

#[test]
fn the_players_colours_go_on_numbers_and_units_and_make_an_outline() {
    let mut bench = Bench::new();
    let e = element(
        "BPMCounter",
        json!({
            "tint_colour": "#102030", "unit_colour": "#FF0000",
            "outline_width": 1.5, "outline_colour": "#00FF00",
        }),
    );
    let info = bench.info(&e);
    let colours: Vec<_> = info.runs.iter().map(|r| r.colour).collect();
    assert_eq!(colours, [hex(0x102030), hex(0xff0000)]);
    assert_eq!(info.outline(), Some((1.5, hex(0x00ff00))));
    let plain = bench.info(&element("BPMCounter", json!({})));
    assert_eq!(info.max_glyphs(), 9 * plain.max_glyphs());
    // A rank's colours tell something.
    let rank = element("DefaultRankDisplay", json!({"tint_colour": "#102030"}));
    assert_ne!(bench.info(&rank).runs[0].colour, hex(0x102030));
}
