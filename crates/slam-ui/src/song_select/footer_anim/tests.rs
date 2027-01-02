use super::*;

const MS: u64 = 1_000_000;

/// Runs the animation for `ms` in 10 ms frames.
fn run(
    a: &mut FooterAnim,
    from: u64,
    ms: u64,
    h: Option<FooterButton>,
    p: Option<FooterButton>,
) -> u64 {
    let theme = Theme::default();
    let mut now = from;
    while now < from + ms * MS {
        now += 10 * MS;
        a.update(now, h, p, &theme);
    }
    now
}

#[test]
fn hover_fades_in_and_out() {
    let theme = Theme::default();
    let mut a = FooterAnim::default();
    a.update(0, None, None, &theme);
    a.update(50 * MS, Some(FooterButton::Back), None, &theme);
    let mid = a.hover(FooterButton::Back);
    assert!(mid > 0.0 && mid < 1.0, "{mid}");
    assert_eq!(a.hover(FooterButton::Mods), 0.0);
    let now = run(&mut a, 50 * MS, 300, Some(FooterButton::Back), None);
    assert_eq!(a.hover(FooterButton::Back), 1.0);
    run(&mut a, now, 300, None, None);
    assert_eq!(a.hover(FooterButton::Back), 0.0);
}

#[test]
fn press_pops_quickly_and_fades_after_the_release() {
    let theme = Theme::default();
    let mut a = FooterAnim::default();
    a.update(0, None, None, &theme);
    let b = FooterButton::Mods;
    let now = run(&mut a, 0, 100, Some(b), Some(b));
    assert_eq!(a.press(b), 1.0);
    a.update(now + 50 * MS, Some(b), None, &theme);
    let after = a.press(b);
    assert!(after > 0.0 && after < 1.0, "released slowly: {after}");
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
    b.update(0, None, None, &calm);
    b.update(MS, Some(FooterButton::Back), None, &calm);
    assert_eq!(b.hover(FooterButton::Back), 1.0);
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
