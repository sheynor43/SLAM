//! What the choices of a whole profile set: performance, play, the frame rates.

use super::*;

/// The frame rates of the window's sliders, evenly apart; 0 is without a limit. The
/// settings take any other.
pub(in crate::shell::welcome) const RATES: [f64; 12] = [
    60.0, 120.0, 144.0, 165.0, 240.0, 360.0, 480.0, 1000.0, 2000.0, 4000.0, 8000.0, 0.0,
];

pub(in crate::shell::welcome) fn rate_row(id: Id) -> Option<Row> {
    match id {
        DRAW => Some(Row::DrawHz),
        MENU_DRAW => Some(Row::MenuDrawHz),
        _ => None,
    }
}

/// The rate of `row` in hertz on a display of `refresh_hz`, 0 for unlimited.
pub(in crate::shell::welcome) fn rate_of(row: Row, settings: &Settings, refresh_hz: f64) -> f64 {
    let rate = match row {
        Row::DrawHz => settings.frame.draw,
        _ => settings.frame.menu_draw,
    };
    rate.hz(refresh_hz)
}

/// Where `hz` is among [`RATES`], 0 to 1; one between two of them is between their places.
pub(super) fn rate_place(hz: f64) -> f32 {
    let last = RATES.len() - 1;
    if hz <= 0.0 {
        return 1.0;
    }
    let limits = &RATES[..last];
    let above = limits.partition_point(|rate| *rate < hz);
    let at = match above {
        0 => 0.0,
        n if n == limits.len() => (n - 1) as f64,
        n => (n - 1) as f64 + (hz - limits[n - 1]) / (limits[n] - limits[n - 1]),
    };
    (at / last as f64) as f32
}

/// The settings the performance mode turns off, and the standard one puts to their defaults:
/// what the interface moves, blurs and lets glow, and the HUD's counting. The skin, the
/// judgements and the frame limits are not its business.
pub(in crate::shell::welcome) fn set_performance(settings: &mut Settings, on: bool) {
    let usual = Settings::default();
    let general = &mut settings.general;
    general.animations = if on {
        Animations::Off
    } else {
        usual.general.animations
    };
    for (setting, usual) in [
        (&mut general.effects, usual.general.effects),
        (
            &mut general.parallax_enabled,
            usual.general.parallax_enabled,
        ),
        (&mut general.blur, usual.general.blur),
        (&mut general.shadows, usual.general.shadows),
        (&mut general.cursor_trail, usual.general.cursor_trail),
        (&mut general.cursor_ripple, usual.general.cursor_ripple),
        (
            &mut settings.gameplay.hud_animations,
            usual.gameplay.hud_animations,
        ),
    ] {
        *setting = !on && usual;
    }
}

/// Whether `settings` are as [`set_performance`] leaves them.
pub(super) fn performs(settings: &Settings, on: bool) -> bool {
    let mut set = settings.clone();
    set_performance(&mut set, on);
    set == *settings
}

/// The two profiles of the play's settings. `sport`: a black background and nothing that
/// takes the eyes off the objects, or that the player did not mean to press; otherwise all of
/// it as SLAM comes. Sizes, the skin, the keys and the mouse's precision are the player's own.
pub(in crate::shell::welcome) fn set_sport(settings: &mut Settings, sport: bool) {
    let usual = Settings::default().gameplay;
    let play = &mut settings.gameplay;
    play.dim = if sport { 1.0 } else { usual.dim };
    for (setting, usual) in [
        (&mut play.mouse_buttons, usual.mouse_buttons),
        (&mut play.beatmap_skins, usual.beatmap_skins),
        (&mut play.beatmap_colours, usual.beatmap_colours),
        (&mut play.beatmap_hitsounds, usual.beatmap_hitsounds),
        (&mut play.hit_lighting, usual.hit_lighting),
        (&mut play.hit_animations, usual.hit_animations),
        (&mut play.cursor_trail, usual.cursor_trail),
        (&mut play.combo_bursts, usual.combo_bursts),
        (&mut play.countdown, usual.countdown),
        (&mut play.restart_animation, usual.restart_animation),
        (&mut play.cursor_ripple, usual.cursor_ripple),
        (&mut play.snaking_in, usual.snaking_in),
        (&mut play.snaking_out, usual.snaking_out),
    ] {
        *setting = !sport && usual;
    }
}

/// Whether `settings` are as [`set_sport`] leaves them.
pub(super) fn plays(settings: &Settings, sport: bool) -> bool {
    let mut set = settings.clone();
    set_sport(&mut set, sport);
    set == *settings
}
