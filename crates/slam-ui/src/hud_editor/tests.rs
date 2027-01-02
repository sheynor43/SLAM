use std::sync::Arc;

use slam_text::FontRegistry;

use super::layout::{Layer, Paint};
use super::*;
use crate::i18n::Localizer;
use crate::menu::Rect;

const MS: u64 = 1_000_000;
const LATE: u64 = 1_000_000 * MS;

fn labels(language: &str) -> EditorLabels {
    let loc = Localizer::builtin().unwrap();
    loc.set_language(language).unwrap();
    EditorLabels::from_localizer(&loc)
}

/// A screen with what an application does around it.
struct Bed {
    screen: EditorScreen,
    measure: EditorMeasure,
    theme: Theme,
    size: [f32; 2],
    now: u64,
}

fn element(component: usize, position: [f32; 2]) -> LayoutElement {
    let mut e = CATALOGUE[component].element();
    e.anchor = Anchor::TopLeft;
    e.origin = Anchor::TopLeft;
    e.position = position;
    e
}

fn find(name: &str) -> usize {
    CATALOGUE
        .iter()
        .position(|c| c.name_key.ends_with(name))
        .unwrap()
}

fn three() -> Vec<LayoutElement> {
    vec![
        element(find("-score"), [20.0, 20.0]),
        element(find("-health"), [20.0, 200.0]),
        element(find("-text"), [300.0, 300.0]),
    ]
}

impl Bed {
    fn new(source: Source) -> Bed {
        Bed::at(source, three(), [1920.0, 1080.0], Theme::default(), "en")
    }

    fn at(
        source: Source,
        elements: Vec<LayoutElement>,
        size: [f32; 2],
        theme: Theme,
        language: &str,
    ) -> Bed {
        let registry = Arc::new(FontRegistry::with_builtin());
        let measure = EditorMeasure::new(registry, &theme, &labels(language));
        let screen = EditorScreen::new(
            EditorStart {
                title: "Mine".to_owned(),
                source,
                kind: Default::default(),
                elements,
                game_scale: 1.0,
            },
            0,
        );
        let mut bed = Bed {
            screen,
            measure,
            theme,
            size,
            now: MS,
        };
        bed.draw();
        bed
    }

    /// What the HUD drew: every element 120x40 canvas pixels.
    fn draw(&mut self) {
        let layout = self.layout();
        self.screen.poll(&layout, self.now);
        for i in 0..self.screen.document().elements().len() {
            let origin = self.screen.document().origin(i);
            self.screen.set_drawn(
                i,
                Drawn {
                    size: [120.0, 40.0],
                    origin,
                },
            );
        }
        let layout = self.layout();
        self.screen.poll(&layout, self.now);
    }

    fn layout(&mut self) -> EditorLayout {
        let [w, h] = self.size;
        EditorLayout::new(w, h, &self.theme, &mut self.measure, &self.screen.frame())
    }

    fn send(&mut self, input: EditorInput) -> Option<EditorEvent> {
        self.now += 100 * MS;
        let layout = self.layout();
        self.screen.input(input, &layout, self.now)
    }

    fn key(&mut self, key: EditorKey) -> Option<EditorEvent> {
        self.send(EditorInput::Key(key))
    }

    fn mods(&mut self, shift: bool, ctrl: bool, alt: bool) {
        self.send(EditorInput::Modifiers { shift, ctrl, alt });
    }

    /// The middle of what `id` is, scrolled to if it is out of its panel.
    fn place(&mut self, id: Id) -> [f32; 2] {
        for _ in 0..200 {
            let layout = self.layout();
            let (layer, item) = layout
                .layers
                .iter()
                .enumerate()
                .rev()
                .find_map(|(l, items)| Some((l, items.iter().find(|i| i.id == id)?)))
                .unwrap_or_else(|| panic!("no {id:?}"));
            let layer = [Layer::Left, Layer::Right, Layer::Menu]
                .into_iter()
                .find(|l| *l as usize == layer);
            let [x, mut y] = item.rect.centre();
            let Some((layer, true)) = layer.map(|l| (l, item.scrolls)) else {
                return [x, y];
            };
            let (_, scroll, view) = layout.motion(layer, &self.screen.frame(), LATE);
            y -= scroll;
            let view = view.unwrap();
            let out = [view.y - y, y - view.y - view.height];
            if out[0] < 0.0 && out[1] < 0.0 {
                return [x, y];
            }
            self.to(view.centre());
            let lines = if out[0] >= 0.0 { -1.0 } else { 1.0 };
            self.send(EditorInput::Scroll { lines });
        }
        panic!("{id:?} is never in view");
    }

    fn down(&mut self, [x, y]: [f32; 2], button: PointerButton) -> Option<EditorEvent> {
        self.send(EditorInput::Press { x, y, button })
    }

    fn up(&mut self) {
        self.send(EditorInput::Release {
            button: PointerButton::Left,
        });
    }

    fn to(&mut self, [x, y]: [f32; 2]) -> Option<EditorEvent> {
        self.send(EditorInput::Move { x, y })
    }

    fn click(&mut self, id: Id) -> Option<EditorEvent> {
        let at = self.place(id);
        self.to(at);
        let event = self.down(at, PointerButton::Left);
        self.up();
        event
    }

    /// The middle of element `i` in the window.
    fn middle(&mut self, i: usize) -> [f32; 2] {
        let canvas = self.layout().canvas_settled();
        let b = self.screen.document().bounds(i);
        [
            canvas.x + b.x + b.width / 2.0,
            canvas.y + b.y + b.height / 2.0,
        ]
    }

    fn elements(&self) -> &[LayoutElement] {
        self.screen.document().elements()
    }

    fn selected(&self) -> Vec<usize> {
        self.screen.document().selected().to_vec()
    }

    fn drag(&mut self, from: [f32; 2], by: [f32; 2]) {
        self.to(from);
        self.down(from, PointerButton::Left);
        self.to([from[0] + by[0], from[1] + by[1]]);
        self.up();
    }
}

#[test]
fn a_press_selects_ctrl_adds_and_a_drag_moves_as_one_step() {
    let mut bed = Bed::new(Source::Own);
    let (a, b) = (bed.middle(0), bed.middle(2));
    bed.down(a, PointerButton::Left);
    bed.up();
    assert_eq!(bed.selected(), [0]);
    bed.mods(false, true, false);
    bed.down(b, PointerButton::Left);
    bed.up();
    assert_eq!(bed.selected(), [0, 2]);
    bed.mods(false, false, true);
    let before = [bed.elements()[0].position, bed.elements()[2].position];
    let (placement, structure) = (bed.screen.placement(), bed.screen.structure());
    bed.drag(a, [40.0, 30.0]);
    assert!(bed.screen.placement() > placement);
    assert_eq!(bed.screen.structure(), structure);
    assert_ne!(bed.elements()[0].position, before[0]);
    assert_ne!(bed.elements()[2].position, before[1]);
    bed.key(EditorKey::Undo);
    assert_eq!(bed.elements()[0].position, before[0]);
    assert!(!bed.screen.is_changed());
    // A small shake is a press, which leaves only this one selected.
    bed.mods(false, false, false);
    bed.drag(a, [2.0, 0.0]);
    assert_eq!(bed.selected(), [0]);
    assert!(!bed.screen.is_changed());
}

#[test]
fn corner_and_rotation_handles_scale_and_turn() {
    let mut bed = Bed::new(Source::Own);
    let a = bed.middle(2);
    bed.down(a, PointerButton::Left);
    bed.up();
    let frame = bed.screen.frame();
    let layout = bed.layout();
    let bounds = frame.content.bounds.unwrap();
    let canvas = layout.canvas_settled();
    let corner = [
        canvas.x + bounds.x + bounds.width,
        canvas.y + bounds.y + bounds.height,
    ];
    assert_eq!(
        layout.handle_at(&frame, corner),
        Some(Held::Scale(Anchor::BottomRight))
    );
    bed.drag(corner, [60.0, 20.0]);
    assert!(bed.elements()[2].scale[0] > 1.2);
    bed.key(EditorKey::Undo);
    let out = 14.0 * layout.s;
    let turn = [canvas.x + bounds.x - out, canvas.y + bounds.y - out];
    bed.mods(true, false, false);
    bed.drag(turn, [80.0, -30.0]);
    let angle = bed.elements()[2].rotation;
    assert!(angle != 0.0 && angle % 15.0 == 0.0, "{angle}");
}

#[test]
fn the_rubber_band_selects_and_locked_elements_stay_out() {
    let mut bed = Bed::new(Source::Own);
    bed.click(Id::Tab(true));
    bed.click(Id::Lock(0));
    let canvas = bed.layout().canvas_settled();
    bed.to([
        canvas.x + canvas.width - 2.0,
        canvas.y + canvas.height - 2.0,
    ]);
    bed.down(bed.screen.pointer, PointerButton::Left);
    bed.to([canvas.x + 1.0, canvas.y + 1.0]);
    bed.up();
    assert_eq!(bed.selected(), [1, 2]);
    bed.key(EditorKey::SelectAll);
    assert_eq!(bed.selected(), [1, 2]);
    let a = bed.middle(0);
    bed.down(a, PointerButton::Left);
    bed.up();
    assert!(!bed.selected().contains(&0));
}

#[test]
fn every_shortcut_does_its_thing() {
    use EditorKey as K;
    let mut bed = Bed::new(Source::Own);
    let a = bed.middle(0);
    bed.down(a, PointerButton::Left);
    bed.up();
    let start = bed.elements()[0].position;
    bed.key(K::Right);
    bed.mods(true, false, false);
    bed.key(K::Down);
    bed.mods(false, false, false);
    let moved = bed.elements()[0].position;
    assert!((moved[0] - start[0] - 1.0).abs() < 0.01 && (moved[1] - start[1] - 10.0).abs() < 0.01);
    bed.key(K::Left);
    bed.key(K::Up);
    bed.key(K::Undo);
    bed.key(K::Redo);
    bed.key(K::FlipHorizontal);
    assert_eq!(bed.elements()[0].scale[0], -1.0);
    bed.key(K::FlipVertical);
    assert_eq!(bed.elements()[0].scale[1], -1.0);
    bed.key(K::Clone);
    assert_eq!(bed.elements().len(), 4);
    bed.key(K::Delete);
    assert_eq!(bed.elements().len(), 3);
    bed.key(K::SelectAll);
    bed.key(K::Copy);
    bed.key(K::Cut);
    assert!(bed.elements().is_empty());
    let structure = bed.screen.structure();
    bed.key(K::Paste);
    assert_eq!(bed.elements().len(), 3);
    assert!(bed.screen.structure() > structure);
    assert_eq!(bed.key(K::PlayPause), Some(EditorEvent::PlayPause));
    bed.key(K::Panels);
    assert!(bed.screen.frame().content.hidden);
    let layout = bed.layout();
    assert!(layout.canvas_settled().height > layout.canvas_shown.height);
    assert_eq!(
        layout.canvas_rect(&bed.screen.frame(), LATE),
        layout.canvas_hidden
    );
    assert_eq!(bed.key(K::Save), Some(EditorEvent::Save(SaveTo::Layout)));
    // Shift with the right button, and the middle one, delete.
    bed.key(K::Panels);
    bed.key(K::Back);
    bed.draw();
    let c = bed.middle(2);
    bed.mods(true, false, false);
    bed.down(c, PointerButton::Right);
    assert_eq!(bed.elements().len(), 2);
    bed.mods(false, false, false);
    let b = bed.middle(1);
    bed.down(b, PointerButton::Middle);
    assert_eq!(bed.elements().len(), 1);
}

#[test]
fn escape_closes_the_menu_then_deselects_then_asks_to_leave() {
    let mut bed = Bed::new(Source::Own);
    let a = bed.middle(0);
    bed.down(a, PointerButton::Right);
    assert!(bed.screen.frame().menu.open);
    bed.key(EditorKey::Back);
    assert!(!bed.screen.frame().menu.open);
    assert_eq!(bed.selected(), [0]);
    bed.key(EditorKey::Back);
    assert!(bed.selected().is_empty());
    assert_eq!(bed.key(EditorKey::Back), Some(EditorEvent::Leave));
    bed.click(Id::Component(0));
    bed.key(EditorKey::Back);
    assert_eq!(bed.key(EditorKey::Back), None);
    assert_eq!(bed.screen.state.dialog, Some(Dialog::Leave));
    bed.click(Id::Answer(2));
    assert_eq!(bed.screen.state.dialog, None);
    bed.click(Id::Exit);
    assert_eq!(bed.click(Id::Answer(1)), Some(EditorEvent::Leave));
    // Save and leave: the leave comes once the save is done.
    bed.click(Id::Exit);
    assert_eq!(
        bed.click(Id::Answer(0)),
        Some(EditorEvent::Save(SaveTo::Layout))
    );
    let written = bed.elements().to_vec();
    bed.screen.saved("Mine".to_owned(), Source::Own, written);
    let layout = bed.layout();
    assert_eq!(bed.screen.poll(&layout, LATE), Some(EditorEvent::Leave));
}

#[test]
fn menus_and_their_submenus_act() {
    let mut bed = Bed::new(Source::Own);
    let a = bed.middle(0);
    bed.down(a, PointerButton::Right);
    let anchor = bed.place(Id::Entry(0));
    bed.to(anchor);
    // Closest, then the nine anchors.
    bed.click(Id::SubEntry(9));
    assert_eq!(bed.elements()[0].anchor, Anchor::BottomRight);
    assert!(!bed.screen.frame().menu.open);
    bed.click(Id::EditMenu);
    bed.click(Id::Entry(0));
    assert_eq!(bed.elements()[0].anchor, Anchor::TopLeft);
    bed.click(Id::ViewMenu);
    bed.click(Id::Entry(1));
    assert!(!bed.screen.state.snapping);
    bed.click(Id::File);
    assert_eq!(bed.click(Id::Entry(2)), Some(EditorEvent::Export));
    bed.click(Id::Aspect);
    bed.click(Id::Entry(3));
    let canvas = bed.layout().canvas_settled();
    assert!((canvas.width / canvas.height - 4.0 / 3.0).abs() < 0.01);
    bed.screen.set_skins(Arc::from(["a".into(), "b".into()]), 0);
    bed.click(Id::Skin);
    assert_eq!(bed.click(Id::Entry(1)), Some(EditorEvent::PreviewSkin(1)));
}

#[test]
fn saving_follows_the_source() {
    let skin = Source::Skin {
        name: "nm".to_owned(),
    };
    let mut bed = Bed::new(skin);
    assert_eq!(bed.key(EditorKey::Save), None);
    assert_eq!(
        bed.click(Id::Answer(0)),
        Some(EditorEvent::Save(SaveTo::Skin))
    );
    // One save at a time.
    assert_eq!(bed.click(Id::Answer(0)), None);
    bed.screen.save_refused(SaveProblem::Failed);
    bed.click(Id::Way(2));
    bed.send(EditorInput::Type('x'));
    assert_eq!(
        bed.click(Id::Answer(0)),
        Some(EditorEvent::Save(SaveTo::NewSkin("x".to_owned())))
    );
    bed.screen.save_refused(SaveProblem::NameTaken);
    assert!(bed.screen.state.dialog.is_some());
    bed.click(Id::Way(1));
    assert_eq!(
        bed.key(EditorKey::Enter),
        Some(EditorEvent::Save(SaveTo::NewLayout("Mine".to_owned())))
    );
    let written = bed.elements().to_vec();
    bed.screen.saved("Mine".to_owned(), Source::Own, written);
    assert_eq!(bed.screen.state.dialog, None);
    assert_eq!(
        bed.key(EditorKey::Save),
        Some(EditorEvent::Save(SaveTo::Layout))
    );
    // The stable one offers a new layout only.
    let mut bed = Bed::new(Source::Stable);
    bed.key(EditorKey::Save);
    let layout = bed.layout();
    let ways: Vec<Id> = layout.layers[Layer::Dialog as usize]
        .iter()
        .map(|i| i.id)
        .filter(|id| matches!(id, Id::Way(_)))
        .collect();
    assert_eq!(ways, [Id::Way(1)]);
}

#[test]
fn revert_asks_and_returns_to_what_was_saved() {
    let mut bed = Bed::new(Source::Own);
    bed.click(Id::Component(0));
    bed.click(Id::File);
    bed.click(Id::Entry(3));
    bed.click(Id::Answer(0));
    assert_eq!(bed.elements().len(), 3);
    assert!(!bed.screen.is_changed());
}

#[test]
fn layers_drag_reorders_and_the_eye_hides() {
    let mut bed = Bed::new(Source::Own);
    bed.click(Id::Tab(true));
    let top = bed.place(Id::Layer(2));
    let bottom = bed.place(Id::Layer(0));
    let score = bed.elements()[0].component.clone();
    let structure = bed.screen.structure();
    bed.drag(bottom, [0.0, top[1] - bottom[1]]);
    assert_eq!(bed.elements()[2].component, score);
    assert!(bed.screen.structure() > structure);
    let placement = bed.screen.placement();
    bed.click(Id::Eye(0));
    assert!(!bed.elements()[0].visible);
    assert!(bed.screen.placement() > placement);
}

#[test]
fn numbers_and_settings_are_edited_by_their_type() {
    let mut elements = three();
    elements[2].properties.insert("future".to_owned(), 7.into());
    let mut bed = Bed::at(
        Source::Own,
        elements,
        [1920.0, 1080.0],
        Theme::default(),
        "en",
    );
    let a = bed.middle(2);
    bed.down(a, PointerButton::Left);
    bed.up();
    let typed = |bed: &mut Bed, id: FieldId, text: &str| {
        bed.click(Id::Field(id));
        for c in text.chars() {
            bed.send(EditorInput::Type(c));
        }
        bed.key(EditorKey::Enter);
    };
    typed(&mut bed, FieldId::Number(Num::X), "12,5");
    assert_eq!(bed.elements()[2].position[0], 12.5);
    typed(&mut bed, FieldId::Number(Num::Rotation), "-90");
    assert_eq!(bed.elements()[2].rotation, -90.0);
    typed(&mut bed, FieldId::Number(Num::Opacity), "50");
    assert_eq!(bed.elements()[2].alpha, 0.5);
    let structure = bed.screen.structure();
    typed(&mut bed, FieldId::Setting(0), "Hi");
    assert_eq!(bed.elements()[2].properties["text"], "Hi");
    assert!(bed.screen.structure() > structure);
    // The font's dropdown, the typeface, the weight, a swatch and the colour field.
    bed.click(Id::Choice(1));
    bed.click(Id::Entry(3));
    assert_eq!(
        bed.elements()[2].properties["font_family"],
        slam_text::INTER_FAMILY
    );
    bed.click(Id::Choice(3));
    bed.click(Id::Entry(4));
    assert_eq!(bed.elements()[2].properties["text_weight"], 700);
    bed.click(Id::Swatch(4, 2));
    assert_eq!(bed.elements()[2].properties["text_colour"], "#66CCFF");
    typed(&mut bed, FieldId::Setting(4), "nonsense");
    assert_eq!(bed.elements()[2].properties["text_colour"], "#66CCFF");
    assert_eq!(bed.elements()[2].properties["future"], 7);
    // A slider's drag is one step.
    let [_, y] = bed.place(Id::Slider(Num::Size));
    let track = bed.layout().slider_track(Num::Size).unwrap();
    let at = [track.x + 1.0, y];
    bed.down(at, PointerButton::Left);
    bed.to([track.x + track.width, at[1]]);
    bed.up();
    assert_eq!(bed.elements()[2].scale, [3.0, 3.0]);
    bed.key(EditorKey::Undo);
    assert_eq!(bed.elements()[2].scale, [1.0, 1.0]);
}

#[test]
fn colours_have_sliders_and_can_be_given_back() {
    let red = Picked::from_rgb([255, 0, 0]);
    assert_eq!(red.hsv, [0.0, 100.0, 100.0]);
    for rgb in [[18, 200, 77], [1, 2, 3], [255, 255, 255], [90, 0, 255]] {
        assert_eq!(Picked::from_hsv(Picked::from_rgb(rgb).hsv).rgb, rgb);
    }
    let mut bed = Bed::at(
        Source::Own,
        vec![element(find("-unstable-rate"), [500.0, 500.0])],
        [1920.0, 1080.0],
        Theme::default(),
        "en",
    );
    bed.key(EditorKey::SelectAll);
    let tint = |bed: &Bed| bed.elements()[0].properties.get("tint_colour").cloned();
    let settings = settings_of(&bed.elements()[0]);
    let at = settings.iter().position(|s| s.key == "tint_colour");
    let at = at.expect("a colour") as u8;
    // Looking into the field changes nothing.
    bed.click(Id::Field(FieldId::Setting(at)));
    bed.key(EditorKey::Enter);
    assert_eq!(tint(&bed), None);
    bed.click(Id::Swatch(at, 2));
    assert_eq!(tint(&bed), Some("#66CCFF".into()));
    let slide = |bed: &mut Bed, channel: u8, to: f32| {
        let num = Num::Colour(at, channel);
        let [_, y] = bed.place(Id::Slider(num));
        let track = bed.layout().slider_track(num).unwrap();
        bed.down([track.x + 1.0, y], PointerButton::Left);
        bed.to([track.x + track.width * to, y]);
        bed.up();
    };
    // Through a grey the hue stays.
    slide(&mut bed, 1, 0.0);
    assert_eq!(tint(&bed), Some("#FFFFFF".into()));
    slide(&mut bed, 1, 1.0);
    assert_eq!(tint(&bed), Some("#00AAFF".into()));
    bed.click(Id::Swatch(at, OWN_COLOUR));
    assert_eq!(tint(&bed), None);
}

#[test]
fn flags_segments_sprites_and_the_play_bar() {
    let mut elements = vec![element(find("-hit-error"), [20.0, 20.0])];
    elements.push(element(find("-score"), [200.0, 200.0]));
    let mut bed = Bed::at(
        Source::Own,
        elements,
        [1920.0, 1080.0],
        Theme::default(),
        "en",
    );
    bed.click(Id::Tab(true));
    bed.click(Id::Layer(0));
    bed.click(Id::Segment(0, 1));
    assert_eq!(bed.elements()[0].properties["style"], "bar");
    bed.click(Id::Flag(2));
    assert_eq!(bed.elements()[0].properties["colour_bar_visibility"], false);
    bed.click(Id::Layer(1));
    assert_eq!(
        bed.click(Id::Sprites(true)),
        Some(EditorEvent::Sprites { own: true })
    );
    let id = bed.screen.document().id(1);
    bed.screen.set_sprites(id, Some("s1".to_owned()));
    assert_eq!(bed.elements()[1].sprite.as_deref(), Some("s1"));
    assert_eq!(bed.click(Id::Folder), Some(EditorEvent::OpenSprites));
    bed.screen.set_timeline(Timeline {
        at_ms: 0.0,
        length_ms: 100_000.0,
        playing: true,
    });
    let seek = bed.layout().seek;
    let at = [seek.x + seek.width / 2.0, seek.y + 1.0];
    assert_eq!(
        bed.down(at, PointerButton::Left),
        Some(EditorEvent::Seek(50_000.0))
    );
    assert_eq!(
        bed.to([seek.x + seek.width, at[1]]),
        Some(EditorEvent::Seek(100_000.0))
    );
    bed.up();
    assert_eq!(bed.click(Id::Play), Some(EditorEvent::PlayPause));
}

#[test]
fn the_default_text_is_lazers_in_every_language_and_not_a_user_property() {
    let mut bed = Bed::at(
        Source::Own,
        three(),
        [1280.0, 720.0],
        Theme::default(),
        "zh-CN",
    );
    bed.screen.state.doc.select(2, false);
    bed.screen.focus(FieldId::Setting(0));
    assert_eq!(bed.screen.state.field.as_ref().unwrap().text, "Circles!");
    bed.screen.commit_field();
    assert!(!bed.elements()[2].properties.contains_key("text"));
    bed.screen.focus(FieldId::Setting(0));
    bed.screen.state.field.as_mut().unwrap().text = "打圈圈！".into();
    bed.screen.commit_field();
    assert_eq!(bed.elements()[2].properties["text"], "打圈圈！");
}

#[test]
fn every_component_has_a_name_in_all_languages() {
    for language in crate::i18n::BUILTIN_LANGUAGES.iter().map(|l| l.langid) {
        let labels = labels(language);
        for key in labels::KEYS {
            assert_ne!(labels.t(key), *key, "{language} {key}");
        }
        for c in &CATALOGUE {
            if let catalogue::Sample::Label(key) = c.sample {
                assert_ne!(labels.t(key), key);
            }
            assert_ne!(labels.t(c.name_key), c.name_key);
            assert_ne!(labels.t(c.detail_key), c.detail_key);
            assert_eq!(component_name_key(&c.element()), c.name_key);
        }
    }
}

fn overlap(a: &Rect, b: &Rect) -> bool {
    a.x + 0.5 < b.x + b.width
        && b.x + 0.5 < a.x + a.width
        && a.y + 0.5 < b.y + b.height
        && b.y + 0.5 < a.y + a.height
}

/// Texts of a layer stay off each other, inside the window's width and inside their
/// buttons.
fn audit(layout: &EditorLayout, at: &str, failures: &mut Vec<String>) {
    for (k, items) in layout.layers.iter().enumerate() {
        if k == Layer::Canvas as usize {
            continue;
        }
        let texts: Vec<(Rect, &str, bool)> = items
            .iter()
            .filter_map(|i| match &i.paint {
                Paint::Text { line, .. } if i.clip.is_none() && !line.text.is_empty() => {
                    Some((i.rect, line.text.as_str(), i.scrolls))
                }
                _ => None,
            })
            .collect();
        for (i, (r, text, scrolls)) in texts.iter().enumerate() {
            if r.x < -0.5 || r.x + r.width > layout.width + 0.5 {
                failures.push(format!("{at} {k}: \"{text}\" leaves the window {r:?}"));
            }
            // A submenu lies beside its menu, a dialog's texts in one card.
            for (other, second, also) in &texts[..i] {
                if scrolls == also && overlap(r, other) {
                    failures.push(format!("{at} {k}: \"{text}\" over \"{second}\""));
                }
            }
            for item in items {
                let button = matches!(item.paint, Paint::Button { .. }) && item.rect.width > 0.0;
                if button
                    && item.scrolls == *scrolls
                    && item
                        .rect
                        .contains(r.x + r.width / 2.0, r.y + r.height / 2.0)
                    && (r.x < item.rect.x - 0.5
                        || r.x + r.width > item.rect.x + item.rect.width + 0.5)
                {
                    failures.push(format!("{at} {k}: \"{text}\" leaves {:?}", item.id));
                }
            }
        }
    }
}

#[test]
fn texts_stay_in_their_places_at_every_size_scale_and_language() {
    let mut failures = Vec::new();
    for size in [
        [1920.0, 1080.0],
        [1280.0, 720.0],
        [1280.0, 1024.0],
        [2560.0, 1080.0],
    ] {
        for scale in [0.75, 1.0, 1.4] {
            for language in crate::i18n::BUILTIN_LANGUAGES.iter().map(|l| l.langid) {
                let mut theme = Theme::default();
                theme.set_ui_scale(scale);
                let elements = vec![
                    element(find("-judgements"), [20.0, 20.0]),
                    element(find("-attribute"), [200.0, 100.0]),
                    element(find("-hit-error"), [200.0, 300.0]),
                ];
                let skin = Source::Skin {
                    name: "nm monkvax 2026 with a long name".to_owned(),
                };
                let mut bed = Bed::at(skin, elements, size, theme, language);
                let at = format!("{size:?} {scale} {language}");
                bed.screen
                    .set_skins(Arc::from(["nm monkvax 2026 with a long name".into()]), 0);
                bed.screen.set_empty(0b10);
                let mut look = |bed: &mut Bed, what: &str| {
                    let layout = bed.layout();
                    audit(&layout, &format!("{at} {what}"), &mut failures);
                    let canvas = layout.canvas_settled();
                    assert!(canvas.width > 0.0 && canvas.height > 0.0, "{at}");
                    assert!(canvas.x + canvas.width <= size[0] + 0.5, "{at}");
                };
                look(&mut bed, "nothing");
                // By the model: at a large scale a row may be below the fold.
                for i in 0..3 {
                    bed.screen.state.doc.deselect();
                    bed.screen.state.doc.select(i, false);
                    bed.screen.publish();
                    look(&mut bed, "one");
                }
                bed.key(EditorKey::SelectAll);
                look(&mut bed, "all");
                bed.screen.state.layers_tab = true;
                bed.screen.publish();
                look(&mut bed, "layers");
                for id in [Id::File, Id::EditMenu, Id::ViewMenu] {
                    bed.click(id);
                    look(&mut bed, "menu");
                    bed.key(EditorKey::Back);
                }
                bed.key(EditorKey::Save);
                look(&mut bed, "save");
                bed.click(Id::Way(2));
                bed.screen.save_refused(SaveProblem::NameTaken);
                look(&mut bed, "save refused");
                bed.key(EditorKey::Back);
                bed.key(EditorKey::Delete);
                bed.click(Id::Exit);
                look(&mut bed, "leave");
            }
        }
    }
    failures.truncate(40);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn what_changes_during_a_save_is_not_saved_and_does_not_leave() {
    let mut bed = Bed::new(Source::Own);
    let a = bed.middle(0);
    bed.down(a, PointerButton::Left);
    bed.up();
    bed.key(EditorKey::Right);
    bed.key(EditorKey::Back);
    bed.key(EditorKey::Back);
    assert_eq!(
        bed.click(Id::Answer(0)),
        Some(EditorEvent::Save(SaveTo::Layout))
    );
    // Written with a sprite folder, while the first element was deleted.
    let mut written = bed.elements().to_vec();
    written[1].sprite = Some("health-2".to_owned());
    bed.screen.edit(|doc| {
        doc.select(0, false);
        doc.delete();
    });
    bed.screen.saved("Mine".to_owned(), Source::Own, written);
    assert!(bed.screen.is_changed());
    assert_eq!(bed.elements()[0].sprite.as_deref(), Some("health-2"));
    let layout = bed.layout();
    assert_eq!(bed.screen.poll(&layout, LATE), None);
    // Undone, it is what was saved, with the folder.
    bed.key(EditorKey::Undo);
    assert!(!bed.screen.is_changed());
    assert_eq!(bed.elements()[1].sprite.as_deref(), Some("health-2"));
}

#[test]
fn an_attached_element_that_was_moved_goes_back_on_undo() {
    let mut elements = three();
    elements[1].attach = Some(crate::hud_layout::Attach {
        to: elements[0].component.clone(),
        point: Anchor::BottomLeft,
    });
    let mut bed = Bed::at(
        Source::Own,
        elements.clone(),
        [1920.0, 1080.0],
        Theme::default(),
        "en",
    );
    let at = bed.middle(1);
    bed.down(at, PointerButton::Left);
    bed.up();
    let structure = bed.screen.structure();
    bed.key(EditorKey::Right);
    assert!(bed.elements()[1].attach.is_none());
    let moved = bed.screen.structure();
    assert!(moved > structure);
    bed.key(EditorKey::Undo);
    assert_eq!(bed.elements(), elements);
    assert!(bed.screen.structure() > moved);
    assert_eq!(bed.selected(), [1]);
}

#[test]
fn an_image_of_the_skin_is_chosen_from_a_long_list() {
    let mut elements = three();
    elements.push(element(find("-sprite"), [500.0, 100.0]));
    let mut bed = Bed::new(Source::Own);
    bed = Bed::at(Source::Own, elements, bed.size, Theme::default(), "en");
    let names: Vec<Box<str>> = (0..600)
        .map(|i| format!("image-{i:03}.png").into())
        .collect();
    bed.screen.set_images(names.into());
    let at = bed.middle(3);
    bed.down(at, PointerButton::Left);
    bed.up();
    bed.click(Id::Choice(0));
    assert_eq!(bed.click(Id::Entry(0)), Some(EditorEvent::PickImage));
    bed.click(Id::Choice(0));
    // Past the end of a short list's numbers too.
    let (theme, now) = (bed.theme, bed.now);
    let event = bed.screen.click(Id::Entry(600), &theme, now);
    assert_eq!(event, Some(EditorEvent::ImageChosen));
    assert_eq!(bed.elements()[3].properties["sprite_name"], "image-599.png");
}
