use super::super::footer::{FooterLayout, FooterState};
use super::*;

const MS: u64 = 1_000_000;

fn buttons(state: FooterState) -> FooterButtons {
    FooterLayout::new(1920.0, 1080.0, &Theme::default()).buttons(state)
}

fn state(presets: usize, pin: bool, reset: bool) -> FooterState {
    FooterState {
        presets,
        pin,
        reset,
    }
}

/// Runs the animation for `ms` in 10 ms frames.
fn run(
    a: &mut FooterAnim,
    from: u64,
    ms: u64,
    t: &FooterButtons,
    h: Option<FooterButton>,
    p: Option<FooterButton>,
) -> u64 {
    let theme = Theme::default();
    let mut now = from;
    while now < from + ms * MS {
        now += 10 * MS;
        a.update(now, t, h, p, &theme);
    }
    now
}

#[test]
fn hover_fades_in_and_out() {
    let theme = Theme::default();
    let t = buttons(state(0, false, false));
    let mut a = FooterAnim::default();
    a.update(0, &t, None, None, &theme);
    a.update(50 * MS, &t, Some(FooterButton::Back), None, &theme);
    let mid = a.hover(FooterButton::Back);
    assert!(mid > 0.0 && mid < 1.0, "{mid}");
    assert_eq!(a.hover(FooterButton::Mods), 0.0);
    let now = run(&mut a, 50 * MS, 300, &t, Some(FooterButton::Back), None);
    assert_eq!(a.hover(FooterButton::Back), 1.0);
    run(&mut a, now, 300, &t, None, None);
    assert_eq!(a.hover(FooterButton::Back), 0.0);
}

#[test]
fn press_pops_quickly_and_fades_after_the_release() {
    let theme = Theme::default();
    let t = buttons(state(0, false, false));
    let mut a = FooterAnim::default();
    a.update(0, &t, None, None, &theme);
    let b = FooterButton::Mods;
    let now = run(&mut a, 0, 100, &t, Some(b), Some(b));
    assert_eq!(a.press(b), 1.0);
    a.update(now + 50 * MS, &t, Some(b), None, &theme);
    let after = a.press(b);
    assert!(after > 0.0 && after < 1.0, "released slowly: {after}");
}

#[test]
fn presets_slide_in_and_out() {
    let theme = Theme::default();
    let mut a = FooterAnim::default();
    let none = buttons(state(0, false, false));
    a.update(0, &none, None, None, &theme);
    let two = buttons(state(2, false, false));
    a.update(80 * MS, &two, None, None, &theme);
    let p = a.presence().presets;
    assert!(p[0] > 0.0 && p[0] < 1.0 && p[2] == 0.0, "{p:?}");
    let now = run(&mut a, 80 * MS, 400, &two, None, None);
    assert_eq!(&a.presence().presets[..3], &[1.0, 1.0, 0.0]);
    // One is removed: the last place closes gradually.
    let one = buttons(state(1, false, false));
    a.update(now + 80 * MS, &one, None, None, &theme);
    let p = a.presence().presets;
    assert!(p[1] > 0.0 && p[1] < 1.0 && p[0] == 1.0, "{p:?}");
    run(&mut a, now + 80 * MS, 400, &one, None, None);
    assert_eq!(a.presence().presets[1], 0.0);
}

#[test]
fn reset_and_pin_open_and_close() {
    let theme = Theme::default();
    let mut a = FooterAnim::default();
    let off = buttons(state(0, false, false));
    a.update(0, &off, None, None, &theme);
    let on = buttons(state(0, true, true));
    a.update(100 * MS, &on, None, None, &theme);
    assert!(a.presence().reset > 0.0 && a.presence().reset < 1.0);
    assert!(a.presence().pin > 0.0 && a.presence().pin < 1.0);
    let now = run(&mut a, 100 * MS, 400, &on, None, None);
    assert_eq!((a.presence().reset, a.presence().pin), (1.0, 1.0));
    a.update(now + 100 * MS, &off, None, None, &theme);
    assert!(a.presence().reset > 0.0 && a.presence().reset < 1.0);
    run(&mut a, now + 100 * MS, 400, &off, None, None);
    assert_eq!(a.presence().reset, 0.0);
}

#[test]
fn the_animated_layout_slides_what_follows_an_opening_place() {
    let layout = FooterLayout::new(1920.0, 1080.0, &Theme::default());
    let open = |p: f32| {
        layout.animated(&FooterPresence {
            presets: [1.0, p, 0.0, 0.0, 0.0, 0.0],
            pin: 1.0,
            reset: 0.0,
        })
    };
    let (shut, half, full) = (open(0.001), open(0.5), open(1.0));
    let pin = |b: &FooterButtons| b.pin.unwrap().x;
    assert!(pin(&shut) < pin(&half) && pin(&half) < pin(&full));
    // Fully open it equals the target layout.
    let target = layout.buttons(state(2, true, false));
    assert!((pin(&full) - target.pin.unwrap().x).abs() < 0.01);
    assert_eq!(full.preset_count, 2);
}

#[test]
fn the_mods_flash_decays_and_effects_off_skip_everything() {
    let theme = Theme::default();
    let mut a = FooterAnim::default();
    assert_eq!(a.mods_flash(0, &theme), 0.0);
    a.flash_mods(0, &theme);
    assert_eq!(a.mods_flash(0, &theme), 1.0);
    let mid = a.mods_flash(100 * MS, &theme);
    assert!(mid > 0.0 && mid < 1.0);
    assert_eq!(a.mods_flash(2000 * MS, &theme), 0.0);
    let calm = Theme::default().with_effects(false);
    let mut b = FooterAnim::default();
    b.flash_mods(0, &calm);
    assert_eq!(b.mods_flash(0, &calm), 0.0);
    let t = buttons(state(2, true, true));
    b.update(0, &t, None, None, &calm);
    b.update(MS, &t, Some(FooterButton::Back), None, &calm);
    assert_eq!(b.hover(FooterButton::Back), 1.0);
    assert_eq!(b.presence().presets[1], 1.0);
    assert_eq!(b.presence().reset, 1.0);
}

#[test]
fn the_bar_never_jumps_however_often_the_player_turns_back() {
    let theme = Theme::default();
    let mut slide = FooterSlide::default();
    let frame = 4 * MS;
    let mut now = 1000 * MS;
    assert_eq!(slide.step(false, now, &theme), 1.0, "from under the window");
    for _ in 0..200 {
        now += frame;
        slide.step(false, now, &theme);
    }
    let mut last = slide.step(false, now, &theme);
    assert_eq!(last, 0.0);
    // Turned back at all sorts of moments.
    for (leaving, frames) in [(true, 30), (false, 7), (true, 90), (false, 20), (true, 3)] {
        for _ in 0..frames {
            now += frame;
            let down = slide.step(leaving, now, &theme);
            assert!((down - last).abs() < 0.08, "{last} to {down}");
            last = down;
        }
    }
    // Out of sight, and back before the screen counts as away: it still slides in.
    for _ in 0..90 {
        now += frame;
        last = slide.step(true, now, &theme);
    }
    assert_eq!(last, 1.0);
    now += 100 * MS;
    assert_eq!(slide.step(false, now, &theme), 1.0);
    // Away for long, whatever it was before.
    now += 1000 * MS;
    assert_eq!(slide.step(false, now, &theme), 1.0);
}
