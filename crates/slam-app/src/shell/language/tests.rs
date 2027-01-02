use std::sync::atomic::AtomicU64;
use std::time::Instant;

use super::*;

fn localizer() -> Arc<Localizer> {
    Arc::new(Localizer::builtin().unwrap())
}

fn theme_of(settings: &Settings) -> Theme {
    super::super::interface_theme(settings, settings.general.menu_scale)
}

fn russian() -> Settings {
    let mut settings = Settings::default();
    settings.general.language = Some("ru".to_owned());
    settings
}

#[test]
fn a_new_language_switches_the_localizer_and_asks_for_views() {
    let (link, _views, (mut requests, _out, _old)) = rings();
    let localizer = localizer();
    let mut applied = AppliedLanguage::new(
        Arc::clone(&localizer),
        None,
        Some(link),
        theme_of(&Settings::default()),
        slam_osu::RulesProfile::default(),
    );
    let settings = Settings::default();
    let rows = Rows::new(&settings);
    applied.apply(&settings, &rows, theme_of(&settings));
    // Nothing changed: no switch, no request.
    assert_eq!(localizer.generation(), 0);
    assert!(requests.pop().is_err());
    let settings = russian();
    applied.apply(&settings, &rows, theme_of(&settings));
    assert_eq!(localizer.format("settings-layout-language", None), "Язык");
    let rebuild = requests.pop().expect("views asked for");
    assert_eq!(rebuild.settings.general.language.as_deref(), Some("ru"));
    assert_eq!((rebuild.switch, applied.switches()), (1, 1));
    // Applied: the next ticks ask for nothing more.
    applied.apply(&settings, &rows, theme_of(&settings));
    assert!(requests.pop().is_err());
    assert_eq!(localizer.generation(), 1);
}

#[test]
fn another_colour_scheme_asks_for_views_but_a_menu_scale_alone_does_not() {
    let (link, _views, (mut requests, _out, _old)) = rings();
    let localizer = localizer();
    let mut applied = AppliedLanguage::new(
        Arc::clone(&localizer),
        None,
        Some(link),
        theme_of(&Settings::default()),
        slam_osu::RulesProfile::default(),
    );
    let mut settings = Settings::default();
    let rows = Rows::new(&settings);
    settings.general.colour_scheme = slam_ui::theme::ColourScheme::Blue;
    assert!(
        !applied.apply(&settings, &rows, theme_of(&settings)),
        "the language did not switch"
    );
    let rebuild = requests.pop().expect("views asked for");
    assert_eq!(rebuild.theme.scheme, slam_ui::theme::ColourScheme::Blue);
    applied.apply(&settings, &rows, theme_of(&settings));
    assert!(requests.pop().is_err());
    settings.general.menu_scale = 1.25;
    applied.apply(&settings, &rows, theme_of(&settings));
    assert!(requests.pop().is_err(), "a scale step rebuilds no views");
    settings.general.colour_scheme = slam_ui::theme::ColourScheme::Pink;
    applied.apply(&settings, &rows, theme_of(&settings));
    let rebuild = requests.pop().expect("views asked for");
    assert_eq!(
        rebuild.theme.ui_scale, 1.25,
        "a rebuild carries the current scale"
    );
    assert_eq!((rebuild.switch, applied.switches()), (2, 2));
    assert_eq!(localizer.generation(), 0);
}

#[test]
fn back_to_no_language_is_english() {
    let localizer = localizer();
    localizer.set_language("ru").unwrap();
    let mut applied = AppliedLanguage::new(
        Arc::clone(&localizer),
        Some("ru".to_owned()),
        None,
        theme_of(&Settings::default()),
        slam_osu::RulesProfile::default(),
    );
    let settings = Settings::default();
    applied.apply(&settings, &Rows::new(&settings), theme_of(&settings));
    assert_eq!(localizer.language().to_string(), FALLBACK_LANGUAGE);
}

#[test]
fn a_request_the_full_ring_refuses_goes_next_tick() {
    let (link, _views, (mut requests, _out, _old)) = rings();
    let mut applied = AppliedLanguage::new(
        localizer(),
        None,
        Some(link),
        theme_of(&Settings::default()),
        slam_osu::RulesProfile::default(),
    );
    let rows = Rows::new(&Settings::default());
    // Two switches fill the ring; the third waits.
    let mut settings = russian();
    for language in ["ru", "en", "ru"] {
        settings.general.language = Some(language.to_owned());
        applied.apply(&settings, &rows, theme_of(&settings));
    }
    assert!(applied.pending.is_some());
    assert!(requests.pop().is_ok());
    applied.apply(&settings, &rows, theme_of(&settings));
    assert!(applied.pending.is_none());
    let languages: Vec<_> = std::iter::from_fn(|| requests.pop().ok())
        .map(|r| r.settings.general.language)
        .collect();
    assert_eq!(
        languages,
        [Some("en".to_owned()), Some("ru".to_owned())],
        "in the order switched"
    );
}

#[test]
fn the_thread_lays_out_views_and_frees_the_ones_given_back() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let localizer = localizer();
    let (mut link, mut views, thread) = spawn(
        registry,
        Arc::clone(&localizer),
        Arc::new(AtomicU64::new(crate::play::pack_size(1920, 1080))),
    )
    .expect("thread starts");
    let settings = russian();
    localizer.set_language("ru").unwrap();
    let rebuild = Box::new(Rebuild {
        rows: Rows::new(&settings),
        theme: theme_of(&settings),
        settings,
        switch: 7,
    });
    assert!(link.request(rebuild).is_ok());
    let deadline = Instant::now() + Duration::from_secs(20);
    let received = loop {
        if let Some(views) = views.take() {
            break views;
        }
        assert!(Instant::now() < deadline, "no views");
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(received.switch, 7, "numbered as the request");
    views.give_back(received);
    // The thread empties the ring of old views.
    let deadline = Instant::now() + Duration::from_secs(5);
    while views.old.slots() < RING * 2 {
        assert!(Instant::now() < deadline, "old views not freed");
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(thread);
}

#[test]
fn take_keeps_the_newest_views_and_gives_the_older_back() {
    on_big_stack(take_keeps_the_newest_views_and_gives_the_older_back_on_a_big_stack);
}

fn take_keeps_the_newest_views_and_gives_the_older_back_on_a_big_stack() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let settings = Settings::default();
    let rows = Rows::new(&settings);
    let localizer = localizer();
    let (_link, mut views, (_requests, mut out, mut old)) = rings();
    let make = || boxed_views(&registry, &localizer, &rows, &settings);
    let (first, second) = (make(), make());
    let newest: *const InterfaceViews = &*second;
    assert!(out.push(first).is_ok());
    assert!(out.push(second).is_ok());
    let taken = views.take().expect("views arrived");
    assert!(std::ptr::eq(&*taken, newest));
    assert!(old.pop().is_ok(), "the older one went back");
    assert!(old.pop().is_err());
    assert!(views.take().is_none());
}

#[test]
fn an_unknown_language_asks_for_no_views() {
    let (link, _views, (mut requests, _out, _old)) = rings();
    let localizer = localizer();
    let mut applied = AppliedLanguage::new(
        Arc::clone(&localizer),
        None,
        Some(link),
        theme_of(&Settings::default()),
        slam_osu::RulesProfile::default(),
    );
    let mut settings = Settings::default();
    settings.general.language = Some("de".to_owned());
    applied.apply(&settings, &Rows::new(&settings), theme_of(&settings));
    assert!(requests.pop().is_err());
    assert_eq!(localizer.generation(), 0);
}

/// The views, on the heap once made: two of them would fill a test thread's stack.
#[inline(never)]
/// The views, boxed. Tests that make them run on [`on_big_stack`].
fn boxed_views(
    registry: &Arc<FontRegistry>,
    localizer: &Localizer,
    rows: &Rows,
    settings: &Settings,
) -> Box<InterfaceViews> {
    Box::new(interface_views(
        registry,
        theme_of(&Settings::default()),
        localizer,
        rows,
        settings,
    ))
}

/// Runs a test on a thread with the language thread's stack: a debug build's copies of the
/// views while they are made outgrow a test thread's stack on Windows.
fn on_big_stack(test: fn()) {
    let thread = std::thread::Builder::new()
        .stack_size(super::LANGUAGE_STACK)
        .spawn(test)
        .expect("test thread");
    if let Err(panic) = thread.join() {
        std::panic::resume_unwind(panic);
    }
}

#[test]
fn dropdowns_that_came_before_the_new_screen_move_to_it() {
    on_big_stack(dropdowns_that_came_before_the_new_screen_move_to_it_on_a_big_stack);
}

fn dropdowns_that_came_before_the_new_screen_move_to_it_on_a_big_stack() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let settings = Settings::default();
    let localizer = localizer();
    let mut rows = Rows::new(&settings);
    // Laid out before the skins of a new folder came.
    let mut new = boxed_views(&registry, &localizer, &rows, &settings);
    rows.swap_skins(&mut vec!["Alpha".to_owned(), "beta".to_owned()]);
    let mut old = boxed_views(&registry, &localizer, &rows, &settings);
    let row = crate::shell::rows::skin_row();
    let options = |screen: &mut SettingsView| screen.dropdown_mut(row).map(|v| v.options());
    assert_eq!(options(&mut old.settings), Some(3));
    assert_eq!(options(&mut new.settings), Some(1));
    carry_dropdowns(&mut old.settings, &mut new.settings, &[row]);
    assert_eq!(options(&mut new.settings), Some(3));
    assert_eq!(options(&mut old.settings), Some(1));
}

/// Views numbered by their switch.
#[derive(Debug, PartialEq)]
struct Views(u64);

impl Numbered for Views {
    fn switch(&self) -> u64 {
        self.0
    }
}

#[test]
fn prepared_views_wait_for_glyphs_while_the_old_views_stay_shown() {
    let mut swap = LanguageSwap::<Views>::default();
    assert_eq!(swap.receive(1, None), None);
    assert_eq!(swap.take(|_| true), None);
    assert_eq!(swap.receive(1, Some(Views(1))), None);
    assert_eq!(swap.take(|_| false), None);
    assert_eq!(swap.shown, 0);
    assert_eq!(swap.take(|_| true), Some(Views(1)));
    assert_eq!(swap.receive(1, Some(Views(1))), Some(Views(1)));
}

#[test]
fn an_obsolete_rebuild_is_returned_and_never_shown() {
    let mut swap = LanguageSwap::<Views>::default();
    assert_eq!(swap.receive(2, Some(Views(1))), Some(Views(1)));
    assert_eq!(swap.take(|_| true), None);
    assert_eq!(swap.receive(2, Some(Views(2))), None);
    assert_eq!(swap.take(|_| true), Some(Views(2)));
}

#[test]
fn views_that_arrive_first_wait_for_their_matching_snapshot() {
    let mut swap = LanguageSwap::<Views>::default();
    assert_eq!(swap.receive(0, Some(Views(1))), None);
    assert_eq!(swap.take(|_| true), None);
    assert_eq!(swap.receive(0, Some(Views(2))), Some(Views(1)));
    assert_eq!(swap.receive(1, None), None);
    assert_eq!(swap.take(|_| true), None);
    assert_eq!(swap.receive(2, None), None);
    assert_eq!(swap.take(|_| true), Some(Views(2)));
}
