//! The skin builder's steady state does not touch the allocator: input and the frame.

use std::sync::Arc;

use slam_testkit::assert_no_alloc;
use slam_ui::settings_screen::SettingsInput;
use slam_ui::skin_builder::{BuilderLayout, Preview, SkinBuilder, SourceChoice};
use slam_ui::theme::Theme;

slam_testkit::install_counting_allocator!();

#[test]
fn input_and_frame_do_not_allocate() {
    let names = |l: &[&str]| -> Arc<[String]> { l.iter().map(|s| (*s).to_owned()).collect() };
    let mut b = SkinBuilder::new();
    b.set_skins(names(&["S1", "S2"]));
    b.set_profiles(names(&["A", "B"]), Some(0));
    b.set_base_name(Some(Arc::from("S1")));
    b.set_files_available(true);
    b.set_previews(Preview::Sample, Preview::None);
    b.set_source("hitcircle", Some(SourceChoice::Default));
    let layout = BuilderLayout::new(1280.0, 720.0, &Theme::default());
    assert_no_alloc(|| {
        for round in 0..2u64 {
            for input in [
                SettingsInput::Down,
                SettingsInput::Right,
                SettingsInput::Down,
                SettingsInput::Right,
                SettingsInput::Down,
                SettingsInput::Up,
                SettingsInput::Activate,
                SettingsInput::NextSection,
                SettingsInput::PrevSection,
                SettingsInput::Left,
                SettingsInput::Scroll { lines: 3.0 },
                SettingsInput::PointerMove { x: 300.0, y: 200.0 },
                SettingsInput::PointerPress { x: 300.0, y: 200.0 },
                SettingsInput::PointerRelease,
                SettingsInput::Clear,
                SettingsInput::Back,
            ] {
                std::hint::black_box(b.input(input, &layout, round));
            }
            b.set_notice(Some(slam_ui::skin_builder::Notice::SaveFailed));
            b.hold_delete(false, round);
            std::hint::black_box(b.poll(round));
            std::hint::black_box(b.frame());
        }
    });
}
