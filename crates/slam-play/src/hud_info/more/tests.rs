use serde_json::{Value, json};
use slam_render::textures::TextureId;
use slam_render::{Extent, Origin};
use slam_text::{FontRegistry, LayoutContext};
use slam_ui::hud_layout::Anchor;

use super::super::{InfoElement, MAX_INFO_SHAPES};
use super::*;
use slam_render::atlas::UvRect;

fn styled(kind: ComponentKind, properties: Value) -> LayoutElement {
    let mut e = LayoutElement::new(kind, Anchor::TopLeft, [0.0, 0.0]);
    e.properties = properties.as_object().unwrap().clone();
    e
}

fn class(name: &str, properties: Value) -> LayoutElement {
    let kind = ComponentKind::Unknown(format!("osu.Game.Some.{name}"));
    styled(kind, properties)
}

struct Bench {
    context: LayoutContext,
    registry: FontRegistry,
    texts: BeatmapTexts,
    frame: InfoFrame,
}

impl Bench {
    fn new() -> Bench {
        let hud_mod = |acronym: &str, extended: &str| HudMod {
            acronym: acronym.into(),
            colour: Color::WHITE,
            extended: extended.into(),
        };
        let key = |label, count, held| KeyNow { label, count, held };
        Bench {
            context: LayoutContext::new(),
            registry: FontRegistry::with_builtin(),
            texts: BeatmapTexts {
                info: crate::hud_info::tests::info_labels(),
                mods: vec![hud_mod("HD", ""), hud_mod("DT", "1.30x")],
                player: "Guest".into(),
                ..BeatmapTexts::default()
            },
            frame: InfoFrame {
                scale: 1.0,
                own_scale: 1.0,
                screen: 1000.0,
                pivot: 0.0,
                health: 1.0,
                keys: [
                    key("B1", 12, true),
                    key("B2", 3, false),
                    key("B3", 0, false),
                    key("", 0, false),
                ],
                key_count: 3,
                rolled: (0, 1.0),
                animations: false,
                last: 0.0,
                playing: true,
            },
        }
    }

    fn made(&mut self, e: &LayoutElement, values: &HudValues, times: &[f64]) -> InfoElement {
        let mut info = InfoElement::new(e, &self.texts, &mut self.context, &self.registry).unwrap();
        for &time in times {
            self.update(&mut info, values, time);
        }
        info
    }

    fn update(&mut self, info: &mut InfoElement, values: &HudValues, time: f64) {
        info.update(
            &mut self.context,
            &self.registry,
            values,
            time,
            self.frame,
            (0.0, [0.0; 2]),
        );
    }
}

fn texts(info: &InfoElement) -> Vec<&str> {
    let text = |r: &Run| r.fixed_text.clone().unwrap_or_default();
    info.runs
        .iter()
        .map(|r| {
            if text(r).is_empty() {
                r.text.as_str()
            } else {
                r.fixed_text.as_deref().unwrap()
            }
        })
        .collect()
}

fn region(id: u32) -> AtlasRegion {
    AtlasRegion {
        texture: TextureId(id),
        uv: UvRect::FULL,
        origin: Origin { x: 0, y: 0 },
        size: Extent::new(8, 8),
    }
}

fn shapes(info: &InfoElement) -> SpriteBatch {
    let mut batch = SpriteBatch::new();
    info.push_shapes(&mut batch, 1.0, region(1), region(2));
    batch
}

/// The box around the shapes: left, top, right, bottom.
fn around(batch: &SpriteBatch) -> [f32; 4] {
    let at = |i: usize| batch.vertices().iter().map(move |v| v.position[i]);
    [
        at(0).fold(f32::MAX, f32::min),
        at(1).fold(f32::MAX, f32::min),
        at(0).fold(f32::MIN, f32::max),
        at(1).fold(f32::MIN, f32::max),
    ]
}

#[test]
fn an_argon_counter_has_its_digits_over_a_wireframe() {
    let mut bench = Bench::new();
    let argon = json!({"style": "argon"});
    let values = HudValues {
        score: 1234,
        accuracy: 0.9876,
        ..HudValues::default()
    };
    let score = bench.made(
        &styled(ComponentKind::Score, argon.clone()),
        &values,
        &[0.0],
    );
    assert_eq!(texts(&score), ["SCORE", "888888", "1234"]);
    // Six cells 28 apart and the label above; the digits end where the wireframe does.
    assert_eq!(score.size(), [6.0 * 28.0 + 2.0, 42.0]);
    assert_eq!(score.runs[2].at[0] - score.runs[1].at[0], 2.0 * 28.0);
    let accuracy = bench.made(&styled(ComponentKind::Accuracy, argon), &values, &[0.0]);
    let shown = ["ACCURACY", "888", "98", "88", "76", ".", "8", "%"];
    assert_eq!(texts(&accuracy), shown);
    assert_eq!(accuracy.size()[0], 86.0 + 2.25 + 29.0 + 30.0);
    // Without the label its room goes too.
    let bare = json!({"style": "argon", "show_label": false});
    let bare = bench.made(&styled(ComponentKind::Score, bare), &values, &[0.0]);
    assert_eq!((bare.size()[1], bare.texts().count()), (30.0, 2));
}

#[test]
fn an_argon_combo_jumps_and_a_miss_shows_red() {
    let mut bench = Bench::new();
    let e = styled(ComponentKind::Combo, json!({"style": "argon"}));
    let values = |combo| HudValues {
        combo,
        ..HudValues::default()
    };
    let mut info = bench.made(&e, &values(9), &[0.0]);
    let pop = |info: &InfoElement| match &info.kind {
        super::super::Kind::More(More::Argon { pop, .. }) => *pop,
        _ => panic!("another kind"),
    };
    assert_eq!((pop(&info).scale, pop(&info).red), (1.0, 0.0));
    bench.update(&mut info, &values(10), 100.0);
    assert!((pop(&info).scale - 1.1).abs() < 1e-6);
    assert_eq!(texts(&info)[1..], ["888", "10x"]);
    bench.update(&mut info, &values(10), 600.0);
    assert_eq!(pop(&info).scale, 1.0);
    bench.update(&mut info, &values(0), 700.0);
    assert!((pop(&info).scale - 0.8).abs() < 1e-6 && pop(&info).red == 1.0);
    // Hits after it end the jump, not the flash.
    bench.update(&mut info, &values(1), 800.0);
    assert!(pop(&info).red > 0.5);
    bench.update(&mut info, &values(1), 2700.0);
    assert_eq!((pop(&info).scale, pop(&info).red), (1.0, 0.0));
}

#[test]
fn argon_judgements_share_their_wireframe_in_a_column() {
    let mut bench = Bench::new();
    let values = HudValues {
        counts: [1234, 5, 0, 1],
        ..HudValues::default()
    };
    let row = bench.made(
        &class("ArgonJudgementCounterDisplay", json!({})),
        &values,
        &[0.0],
    );
    assert_eq!(texts(&row)[..3], ["GREAT", "8888", "1234"]);
    assert_eq!(texts(&row)[3..6], ["OK", "88", "5"]);
    let column = class("ArgonJudgementCounterDisplay", json!({"flow_direction": 1}));
    let column = bench.made(&column, &values, &[0.0]);
    assert_eq!(texts(&column)[3..6], ["OK", "8888", "5"]);
    assert_eq!(column.size(), [4.0 * 28.0 + 2.0, 4.0 * 42.0 + 3.0 * 16.0]);
}

#[test]
fn mods_overlap_until_they_are_expanded() {
    let mut bench = Bench::new();
    let values = HudValues::default();
    let mut width = |properties| {
        let e = styled(ComponentKind::ModDisplay, properties);
        let info = bench.made(&e, &values, &[0.0]);
        assert!(shapes(&info).len() <= MAX_INFO_SHAPES);
        info.size()[0]
    };
    // An icon is 48 wide, a rate beside it adds 94 with 22 under the icon, all at 0.6.
    let long = (58.0 + 116.0) * 0.6;
    assert!((width(json!({})) - (48.0 - 25.0 + long)).abs() < 1e-3);
    let expanded = json!({"expansion_mode_setting": 1});
    assert!((width(expanded) - (48.0 + 5.0 + long)).abs() < 1e-3);
    let short = json!({"show_extended_information": false});
    assert!((width(short) - (48.0 - 25.0 + 48.0)).abs() < 1e-3);
    // No mods still take the room of one.
    bench.texts.mods.clear();
    let e = styled(ComponentKind::ModDisplay, json!({}));
    assert_eq!(bench.made(&e, &values, &[0.0]).size(), [48.0; 2]);
}

#[test]
fn a_wedge_slants_about_its_origin() {
    let mut bench = Bench::new();
    let values = HudValues::default();
    let e = class("ArgonWedgePiece", json!({}));
    let top = around(&shapes(&bench.made(&e, &values, &[0.0])));
    // From its top left it leans back as it goes down.
    // Half a pixel more: the edge is soft.
    assert!((top[1] + 0.5).abs() < 0.01 && (top[3] - 100.5).abs() < 0.01);
    assert!((top[0] - (10.0 - 0.8 * 100.0)).abs() < 6.0, "{top:?}");
    bench.frame.pivot = 1.0;
    let bottom = around(&shapes(&bench.made(&e, &values, &[0.0])));
    assert!((bottom[0] - top[0] - 80.0).abs() < 1e-3);
    bench.frame.pivot = 0.5;
    let inverted = class("ArgonWedgePiece", json!({"invert_shear": true}));
    let inverted = shapes(&bench.made(&inverted, &values, &[0.0]));
    let alpha = |v: &slam_render::sprite::SpriteVertex| v.colour[3];
    assert_eq!(alpha(&inverted.vertices()[0]), 0.0);
    let most = inverted.vertices().iter().map(alpha).fold(0.0, f32::max);
    assert!((most - 0.25).abs() < 1e-6);
}

#[test]
fn the_argon_bar_follows_the_health_and_holds_what_a_miss_took() {
    let mut bench = Bench::new();
    let e = styled(
        ComponentKind::Health,
        json!({"style": "argon", "use_relative_size": false, "lazer_width": 300.0}),
    );
    let values = |misses| HudValues {
        counts: [0, 0, 0, misses],
        ..HudValues::default()
    };
    let mut info = bench.made(&e, &values(0), &[0.0, 1000.0, 2000.0]);
    assert_eq!(info.size(), [300.0, 40.0]);
    let bar = |info: &InfoElement| match &info.kind {
        super::super::Kind::More(More::ArgonHealth(bar)) => (**bar).clone(),
        _ => panic!("another kind"),
    };
    assert!(bar(&info).health > 0.999);
    // The tube runs from end to end and stays in its box.
    let batch = shapes(&info);
    assert!(batch.len() <= MAX_ARGON_BAR);
    let path = bar(&info).path;
    assert_eq!((path[0], path[PATH - 1]), ([10.0, 10.0], [290.0, 30.0]));
    assert_eq!(bar(&info).along[PATH - 1], 1.0);
    bench.frame.health = 0.5;
    bench.update(&mut info, &values(1), 2100.0);
    bench.update(&mut info, &values(1), 2500.0);
    let held = bar(&info);
    assert!(held.health < 0.51 && held.glow > 0.999 && held.missed_at == Some(2100.0));
    bench.update(&mut info, &values(1), 2600.0);
    bench.update(&mut info, &values(1), 3600.0);
    assert!(bar(&info).glow < 0.51 && bar(&info).missed_at.is_none());
    assert!(shapes(&info).len() <= MAX_ARGON_BAR);
}

#[test]
fn keys_show_what_the_overlay_counts() {
    let mut bench = Bench::new();
    let values = HudValues::default();
    let e = styled(ComponentKind::KeyCounter, json!({"style": "argon"}));
    let info = bench.made(&e, &values, &[0.0, 100.0]);
    assert_eq!(texts(&info)[..4], ["B1", "12", "B2", "3"]);
    let shown = |n| grouped(n).as_str().to_owned();
    assert_eq!([shown(999), shown(1_002)], ["999", "1,002"]);
    assert_eq!(shown(1_000_002), "1,000,002");
    assert_eq!(info.size(), [3.0 * 54.5 - 2.0, 45.0]);
    // Three keys of a name and a count; the held one's line is down.
    assert_eq!(info.texts().count(), 6);
    assert!((around(&shapes(&info))[3] - 9.0).abs() < 0.01);
    let e = styled(ComponentKind::KeyCounter, json!({"style": "triangles"}));
    assert_eq!(bench.made(&e, &values, &[0.0]).size(), [3.0 * 79.0, 128.0]);
    bench.frame.key_count = 4;
    assert!(shapes(&bench.made(&e, &values, &[0.0])).len() <= MAX_INFO_SHAPES);
}

#[test]
fn the_player_has_a_name_and_a_letter() {
    let mut bench = Bench::new();
    let values = HudValues::default();
    let name = bench.made(&class("PlayerName", json!({})), &values, &[0.0]);
    assert_eq!(texts(&name), ["Guest"]);
    assert_eq!(name.size()[1], 40.0);
    let avatar = bench.made(&class("PlayerAvatar", json!({})), &values, &[0.0]);
    assert_eq!((texts(&avatar), avatar.size()), (vec!["G"], [80.0; 2]));
}

#[test]
fn argon_counters_roll_for_a_quarter_of_a_second() {
    let mut bench = Bench::new();
    bench.frame.animations = true;
    let e = styled(ComponentKind::Score, json!({"style": "argon"}));
    let values = |score| HudValues {
        score,
        ..HudValues::default()
    };
    let mut info = bench.made(&e, &values(0), &[0.0]);
    bench.frame.last = 0.0;
    bench.update(&mut info, &values(1000), 100.0);
    bench.update(&mut info, &values(1000), 225.0);
    // Half way, on the way out quadratically.
    assert_eq!(texts(&info)[2], "750");
    bench.update(&mut info, &values(1000), 350.0);
    assert_eq!(texts(&info)[2], "1000");
}
