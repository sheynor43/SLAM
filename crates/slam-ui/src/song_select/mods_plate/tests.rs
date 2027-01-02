use std::sync::Arc;

use super::*;
use crate::song_select::{ModColumns, ModSelect};

const MS: u64 = 1_000_000;
const COLUMNS: ModColumns = [
    &["EZ", "NF", "HT"],
    &["HR", "SD", "PF", "DT", "NC", "HD", "FL"],
    &["AT"],
    &["DA", "CL"],
    &[],
    &[],
    &[],
    &[],
    &[],
    &[],
];

struct Rig {
    plate: ModsPlate,
    mods: ModSelect,
    ts: Typesetter,
    theme: Theme,
    room: f32,
}

/// What a frame drew: the plate, the signs and the texts with their places and opacities.
#[derive(Debug, Default)]
struct Drawn {
    plate: Option<Rect>,
    signs: Vec<(Rect, f32)>,
    texts: Vec<(String, f32, f32)>,
}

impl Drawn {
    fn words(&self) -> Vec<&str> {
        self.texts.iter().map(|(text, ..)| text.as_str()).collect()
    }
}

impl Rig {
    fn new(theme: Theme) -> Rig {
        let registry = Arc::new(slam_text::FontRegistry::with_builtin());
        let ts = Typesetter::new(registry, theme.font_weight);
        Rig {
            plate: ModsPlate::new(),
            mods: ModSelect::new(COLUMNS),
            ts,
            theme,
            room: 1000.0,
        }
    }

    fn frame(&mut self, now_ns: u64) -> Drawn {
        self.plate.refresh(
            &mut self.ts,
            &self.mods.snapshot(),
            &COLUMNS,
            self.room,
            &self.theme,
            1.0,
            now_ns,
        );
        let mut drawn = Drawn::default();
        let Drawn {
            plate,
            signs,
            texts,
        } = &mut drawn;
        self.plate.draw(
            &mut PlatePainter {
                panel: &mut |area, _| *plate = Some(*area),
                sign: &mut |area, fill, _| signs.push((*area, fill.a)),
                text: &mut |line, x, _, ink| texts.push((line.text.clone(), x, ink.a)),
            },
            [100.0, 1000.0],
            &self.theme,
            1.0,
            now_ns,
        );
        drawn
    }

    fn length(&self) -> u64 {
        Theme::ns(self.theme.mods_plate_ms)
    }
}

#[test]
fn it_rises_with_the_first_mod_and_goes_down_with_the_last() {
    let mut rig = Rig::new(Theme::default());
    let d = rig.length();
    assert!(rig.frame(0).plate.is_none());
    rig.mods.set_active(1, 3, true);
    rig.mods.set_total_multiplier(1.23);
    rig.frame(MS);
    let half = rig.frame(MS + d / 2).plate.unwrap();
    let up = rig.frame(MS + d);
    let plate = up.plate.unwrap();
    assert!(half.y > plate.y, "{half:?} {plate:?}");
    assert_eq!(half.width, plate.width, "whole while it rises");
    assert_eq!(up.words(), ["DT", "\u{d7}1.23"]);
    // It goes down with its sign on it, and a turn half way goes on from there.
    rig.mods.set_active(1, 3, false);
    let now = 10 * d;
    rig.frame(now);
    let down = rig.frame(now + d / 2);
    assert_eq!(down.words(), ["DT", "\u{d7}1.23"]);
    assert_eq!(down.plate.unwrap().width, plate.width);
    rig.mods.set_active(1, 3, true);
    let turned = rig.frame(now + d / 2);
    assert!((turned.plate.unwrap().y - down.plate.unwrap().y).abs() < 0.01);
    rig.mods.set_active(1, 3, false);
    rig.frame(20 * d);
    assert!(rig.frame(22 * d).plate.is_none());
}

#[test]
fn a_mod_opens_its_place_among_the_others_without_a_jump() {
    let mut rig = Rig::new(Theme::default());
    let d = rig.length();
    rig.mods.set_active(1, 0, true);
    rig.mods.set_active(1, 5, true);
    let before = rig.frame(0);
    assert_eq!(before.words()[..2], ["HR", "HD"]);
    // Double Time goes between them.
    rig.mods.set_active(1, 3, true);
    let mut last = rig.frame(MS).plate.unwrap().width;
    assert!((last - before.plate.unwrap().width).abs() < 0.5);
    for t in (0..=d).step_by((d / 30) as usize) {
        let frame = rig.frame(MS + t);
        let width = frame.plate.unwrap().width;
        assert!(width >= last && width - last < 8.0, "{last} to {width}");
        last = width;
        // The signs keep inside the plate, and off the multiplier.
        let end = frame.texts.last().unwrap().1;
        for (sign, alpha) in frame.signs.iter().filter(|s| s.1 > 0.99) {
            assert!(sign.x + sign.width <= end, "{alpha}");
        }
    }
    assert_eq!(rig.frame(MS + d).words()[..3], ["HR", "DT", "HD"]);
    // Off half way through coming on: back from where it is.
    rig.mods.set_active(0, 1, true);
    rig.frame(5 * d);
    let half = rig.frame(5 * d + d / 2).plate.unwrap().width;
    rig.mods.set_active(0, 1, false);
    assert!((rig.frame(5 * d + d / 2).plate.unwrap().width - half).abs() < 0.01);
    assert!((rig.frame(7 * d).plate.unwrap().width - last).abs() < 0.01);
}

#[test]
fn a_setting_shows_after_its_mod_and_leaves_whole() {
    let mut rig = Rig::new(Theme::default());
    let d = rig.length();
    rig.mods.set_active(1, 3, true);
    let plain = rig.frame(0).plate.unwrap().width;
    rig.mods.set_detail(1, 3, TileDetail::Speed(120));
    rig.frame(MS);
    let shown = rig.frame(MS + d);
    assert_eq!(shown.words()[..2], ["DT", "1.20x"]);
    assert!(shown.plate.unwrap().width > plain);
    rig.mods.set_detail(1, 3, TileDetail::None);
    rig.frame(3 * d);
    let going = rig.frame(3 * d + d / 2);
    assert_eq!(going.words()[..2], ["DT", "1.20x"]);
    assert!((rig.frame(5 * d).plate.unwrap().width - plain).abs() < 0.01);
}

#[test]
fn what_does_not_fit_is_counted() {
    let mut rig = Rig::new(Theme::default());
    let d = rig.length();
    for (column, index) in [
        (0, 1),
        (1, 0),
        (1, 1),
        (1, 3),
        (1, 5),
        (1, 6),
        (3, 0),
        (3, 1),
    ] {
        rig.mods.set_active(column, index, true);
    }
    let all = rig.frame(0);
    assert_eq!(all.signs.len(), MOST);
    assert_eq!(all.words()[MOST], "+2");
    // A narrow window shows fewer, and the plate keeps within it.
    for room in [220.0, 180.0, 140.0] {
        rig.room = room;
        let now = (1000.0 - room) as u64 * d;
        rig.frame(now);
        let frame = rig.frame(now + 2 * d);
        assert!(frame.plate.unwrap().width <= room, "{room}");
        let count = frame.signs.len();
        assert!((1..MOST).contains(&count), "{room}: {count}");
        assert_eq!(frame.words()[count], format!("+{}", 8 - count));
    }
}

#[test]
fn without_full_animations_it_only_fades() {
    let mut rig = Rig::new(Theme::default().with_animations(Animations::Reduced, 1.0));
    rig.frame(0);
    rig.mods.set_active(1, 3, true);
    rig.frame(MS);
    let d = rig.length();
    let half = rig.frame(MS + d / 2);
    let up = rig.frame(MS + 2 * d);
    assert_eq!(half.plate, up.plate);
    assert!(half.texts[0].2 < up.texts[0].2);
}

#[test]
fn a_view_made_anew_goes_on_with_the_plate() {
    let mut rig = Rig::new(Theme::default());
    rig.frame(0);
    rig.mods.set_active(1, 3, true);
    rig.mods.set_detail(1, 3, TileDetail::Speed(120));
    rig.frame(MS);
    let now = MS + rig.length() / 2;
    let before = rig.frame(now);
    let mut new = ModsPlate::new();
    new.carry(&rig.plate);
    rig.plate = new;
    let after = rig.frame(now);
    assert_eq!(after.words(), before.words());
    assert_eq!(after.plate, before.plate);
}
