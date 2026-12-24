use super::*;

fn beatmap(body: &str) -> Beatmap {
    let osu = format!("osu file format v14\n\n{body}");
    Beatmap::decode(osu.as_bytes()).unwrap()
}

fn white() -> AtlasRegion {
    AtlasRegion {
        texture: slam_render::textures::TextureId(1),
        origin: slam_render::Origin { x: 0, y: 0 },
        size: slam_render::Extent {
            width: 4,
            height: 4,
        },
        uv: slam_render::atlas::UvRect::FULL,
    }
}

fn view(strip: PracticeStrip) -> PracticeView {
    let labels = PracticeLabels {
        title: "Practice".into(),
        note: "nothing is saved".into(),
        hint: "click to go there".into(),
        back: "5 s".into(),
        repeat: "Repeat A–B".into(),
        speed: "Speed".into(),
        reset: "Reset".into(),
        end: "Finish".into(),
        metronome: crate::metronome_view::MetronomeLabels {
            title: "Metronome".into(),
            tempo: "From the map:".into(),
            bpm: "BPM".into(),
            volume: "Volume".into(),
            division: "Clicks a beat".into(),
            sound: "Sound".into(),
            sounds: ["Click".into(), "Wood".into(), "Beep".into()],
            accent: "Stress the first beat".into(),
            accent_hint: "It sounds higher".into(),
        },
    };
    PracticeView::new(Arc::new(FontRegistry::with_builtin()), &labels, strip)
}

fn state(open: bool, since: u64) -> PracticeState {
    PracticeState {
        on: true,
        speed: 0.75,
        range: (0.0, 60_000.0),
        open,
        open_since_ns: since,
        ..PracticeState::default()
    }
}

const MS: u64 = 1_000_000;
const MOTION: u64 = 220 * MS;

#[test]
fn the_strip_has_the_notes_density_and_gaps_at_breaks() {
    let mut objects = String::from("[Events]\n2,30000,60000\n\n[HitObjects]\n");
    for t in (0..10_000).step_by(100) {
        objects.push_str(&format!("256,192,{t},1,0\n"));
    }
    objects.push_str("256,192,20000,1,0\n256,192,75000,1,0\n");
    let strip = PracticeStrip::new(&beatmap(&objects));
    let bar = |ms: f64| strip.bars()[(ms / 500.0) as usize];
    assert_eq!(strip.bars().len(), STRIP_BARS);
    assert!(bar(1_000.0) > 0.9);
    // Few notes are not a break.
    assert_eq!(bar(25_000.0), LOWEST);
    assert_eq!(bar(45_000.0), 0.0);
}

#[test]
fn the_bar_opens_slow_at_both_ends_and_turns_round_on_the_way() {
    let mut view = view(PracticeStrip::default());
    let mut at = |open, since, now| {
        view.update(1920.0, 1080.0, &state(open, since), 0.0, now, MOTION);
        view.amount
    };
    assert_eq!(at(false, 0, MS), 0.0);
    assert_eq!(at(true, 1_000 * MS, 1_000 * MS), 0.0);
    assert!(at(true, 1_000 * MS, 1_022 * MS) < 0.02);
    let half = at(true, 1_000 * MS, 1_110 * MS);
    assert!((half - 0.5).abs() < 0.01);
    // Closing again from half way.
    assert!((at(false, 1_110 * MS, 1_110 * MS) - half).abs() < 0.01);
    assert_eq!(at(false, 1_110 * MS, 2_000 * MS), 0.0);
    // Off, at once.
    view.update(1920.0, 1080.0, &state(true, 3_000 * MS), 0.0, 3_000 * MS, 0);
    assert_eq!(view.amount, 1.0);
}

#[test]
fn put_away_it_is_not_there_and_out_it_is_the_whole_bar() {
    let mut view = view(PracticeStrip {
        bars: [0.5; STRIP_BARS],
    });
    let mut batch = ShapeBatch::with_capacity(MAX_PRACTICE_SHAPES);
    let mut shapes = |view: &mut PracticeView, state: PracticeState| {
        batch.clear();
        view.update(1920.0, 1080.0, &state, 30_000.0, 9_000 * MS, MOTION);
        view.push_shapes(
            &mut batch,
            &state,
            30_000.0,
            white(),
            Default::default(),
            true,
        );
        let top = batch
            .vertices()
            .iter()
            .map(|v| v.position[1])
            .fold(f32::MAX, f32::min);
        (batch.len(), top)
    };
    assert_eq!(shapes(&mut view, state(false, 0)).0, 0);
    let (open, top) = shapes(&mut view, state(true, 0));
    assert!(open > STRIP_BARS && open <= MAX_PRACTICE_SHAPES && top < 930.0);
    // Off, nothing.
    assert_eq!(shapes(&mut view, PracticeState::default()).0, 0);
}

/// The bar's row holds its title, what it is for and the buttons with their texts, in every
/// language.
#[test]
fn the_texts_of_the_row_do_not_run_into_the_buttons() {
    let localizer = slam_ui::i18n::Localizer::builtin().unwrap();
    for language in ["en", "ru"] {
        localizer.set_language(language).unwrap();
        let text = |key: &str| localizer.format(key, None).into_owned();
        let labels = PracticeLabels {
            title: text("play-practice-title"),
            note: text("play-practice-note"),
            hint: text("play-practice-hint"),
            back: text("play-practice-back"),
            repeat: text("play-practice-repeat"),
            speed: text("play-practice-speed"),
            reset: text("play-practice-reset"),
            end: text("play-practice-end"),
            metronome: crate::metronome_view::MetronomeLabels {
                title: text("play-metronome"),
                ..Default::default()
            },
        };
        let registry = Arc::new(FontRegistry::with_builtin());
        let mut view = PracticeView::new(registry, &labels, PracticeStrip::default());
        view.update(1920.0, 1080.0, &state(true, 0), 0.0, MOTION, MOTION);
        let bar = BarLayout::new(1920.0, 1080.0);
        let left = bar.plate[0] + PAD * bar.unit + view.title.width() + TITLE_GAP * bar.unit;
        for note in &view.notes {
            let end = left + note.width();
            assert!(end + 10.0 < bar.buttons[0][0], "{language}: {end}");
        }
        for (button, layout) in bar.buttons.iter().zip(&view.buttons) {
            assert!(layout.width() + 12.0 < button[2], "{language}");
        }
    }
}
