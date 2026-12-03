//! The registry helpers of the skin builder (ADR-0193).

use slam_skin::profile::{ElementSource, SkinProfile};
use slam_skin::registry::{
    BUILDER_CATEGORIES, Category, ELEMENTS, element, elements_in, own_file_name,
};

#[test]
fn builder_categories_cover_every_drawn_element_once() {
    assert!(!BUILDER_CATEGORIES.contains(&Category::Interface));
    let shown: usize = BUILDER_CATEGORIES
        .iter()
        .map(|&c| elements_in(c).count())
        .sum();
    let drawn = ELEMENTS
        .iter()
        .filter(|e| e.category != Category::Interface)
        .count();
    assert_eq!(shown, drawn);
    for c in BUILDER_CATEGORIES {
        assert!(elements_in(c).next().is_some(), "{c:?} has no elements");
    }
}

#[test]
fn category_keys_are_distinct() {
    let mut keys: Vec<_> = BUILDER_CATEGORIES.iter().map(|c| c.key()).collect();
    keys.push(Category::Interface.key());
    let n = keys.len();
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(keys.len(), n);
}

#[test]
fn a_file_of_the_element_keeps_its_name() {
    let cursor = element("cursor").unwrap();
    assert_eq!(
        own_file_name(cursor, "/home/me/Cursor@2x.PNG").as_deref(),
        Some("cursor@2x.png")
    );
    let ball = element("slider-ball").unwrap();
    assert_eq!(
        own_file_name(ball, "sliderb3.png").as_deref(),
        Some("sliderb3.png")
    );
}

#[test]
fn another_image_becomes_the_first_image_keeping_2x() {
    let cursor = element("cursor").unwrap();
    assert_eq!(
        own_file_name(cursor, "my art@2x.png").as_deref(),
        Some("cursor@2x.png")
    );
    assert_eq!(
        own_file_name(cursor, "C:\\art\\pic.jpg").as_deref(),
        Some("cursor.jpg")
    );
}

#[test]
fn samples_and_unknown_files() {
    let cursor = element("cursor").unwrap();
    assert_eq!(
        own_file_name(cursor, "click.wav"),
        None,
        "cursor has no samples"
    );
    assert_eq!(own_file_name(cursor, "notes.txt"), None);
    let with_sample = ELEMENTS.iter().find(|e| !e.samples.is_empty()).unwrap();
    let first = with_sample.samples[0].name;
    assert_eq!(
        own_file_name(with_sample, "Boom.OGG"),
        Some(format!("{first}.ogg"))
    );
    assert_eq!(
        own_file_name(with_sample, &format!("{first}.wav")),
        Some(format!("{first}.wav"))
    );
}

#[test]
fn set_source_adds_and_resets_an_override() {
    let mut profile = SkinProfile::default();
    profile.set_source("cursor", Some(ElementSource::Skin("Other".into())));
    assert_eq!(
        profile.source("cursor"),
        Some(&ElementSource::Skin("Other".into()))
    );
    profile.set_source("cursor", None);
    assert_eq!(profile.source("cursor"), None);
    assert!(profile.overrides.is_empty());
}
