//! The layout being edited: its elements, the selection, undo, and what the editor does to
//! them. No drawing and no disk; works in the canvas's pixels.
//!
//! The operations are those of lazer's skin editor. Snapping is ours.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Overlays/SkinEditor/SkinSelectionHandler.cs
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Overlays/SkinEditor/SkinSelectionScaleHandler.cs
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Overlays/SkinEditor/SkinSelectionRotationHandler.cs
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Overlays/SkinEditor/SkinEditor.cs (Copy, Paste, BringSelectionToFront, SendSelectionToBack)

use serde_json::Value;
use slam_render::sprite::Affine;

use super::catalogue::{SPRITE_NAME, is_image};
use crate::hud_layout::{Anchor, LayoutElement, unit_scale};
use crate::menu::Rect;

/// The property that says whether an element keeps its anchor when it is moved (lazer's
/// `UsesFixedAnchor`); an element without it does.
pub const FIXED_ANCHOR: &str = "fixed_anchor";

/// Undo states kept, as lazer's `EditorChangeHandler.MAX_SAVED_STATES`.
const MAX_STATES: usize = 50;

const ANCHORS: [Anchor; 9] = [
    Anchor::TopLeft,
    Anchor::TopCentre,
    Anchor::TopRight,
    Anchor::CentreLeft,
    Anchor::Centre,
    Anchor::CentreRight,
    Anchor::BottomLeft,
    Anchor::BottomCentre,
    Anchor::BottomRight,
];

/// The picture the layout is edited on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Canvas {
    pub width: f32,
    pub height: f32,
    /// The in-game interface scale the elements are shown at (ADR-0118).
    pub game_scale: f32,
}

impl Canvas {
    /// Canvas pixels per layout unit.
    fn unit(&self) -> f32 {
        unit_scale(self.width, self.height) * self.game_scale
    }

    fn anchor(&self, anchor: Anchor) -> [f32; 2] {
        let [x, y] = anchor.fraction();
        [x * self.width, y * self.height]
    }
}

/// An element as the HUD last drew it, in canvas pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drawn {
    /// The size of its box before its own scale.
    pub size: [f32; 2],
    /// Where its origin is.
    pub origin: [f32; 2],
}

/// Which way a mirroring goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Horizontal,
    Vertical,
}

/// Where a snapped selection met something: a line across the canvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Guide {
    /// A vertical line at this x.
    X(f32),
    /// A horizontal line at this y.
    Y(f32),
}

/// What a drag started from.
#[derive(Clone, Debug)]
struct Drag {
    elements: Vec<LayoutElement>,
    origins: Vec<[f32; 2]>,
    bounds: Rect,
}

/// Which edge or middle the selection is aligned by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Centre,
    Right,
    Top,
    Middle,
    Bottom,
}

/// The layout being edited.
#[derive(Clone, Debug)]
pub struct Document {
    canvas: Canvas,
    elements: Vec<LayoutElement>,
    drawn: Vec<Drawn>,
    /// Indices of the selected elements, in the order they were selected.
    selected: Vec<usize>,
    states: Vec<Vec<LayoutElement>>,
    /// The state shown, in `states`.
    current: usize,
    /// The state as it was last saved, if it is still kept.
    saved: Option<usize>,
    /// A number per element that stays with it through reordering and undo.
    ids: Vec<u32>,
    id_states: Vec<Vec<u32>>,
    next_id: u32,
    /// Set between [`Document::begin_edit`] and [`Document::end_edit`].
    holding: bool,
    drag: Option<Drag>,
    clipboard: Vec<LayoutElement>,
    /// The ids of the elements copied; empty for those of another layout.
    clipboard_ids: Vec<u32>,
    /// Whether `clipboard` came from another layout.
    clipboard_foreign: bool,
    copies: u64,
}

fn add(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] + b[0], a[1] + b[1]]
}

fn sub(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

/// The point of a rectangle of `size` at `anchor`.
fn point_of(anchor: Anchor, size: [f32; 2]) -> [f32; 2] {
    let [x, y] = anchor.fraction();
    [x * size[0], y * size[1]]
}

/// The box around `points`; an empty one without any.
fn around(points: impl IntoIterator<Item = [f32; 2]>) -> Rect {
    let mut min = [f32::INFINITY; 2];
    let mut max = [f32::NEG_INFINITY; 2];
    for p in points {
        min = [min[0].min(p[0]), min[1].min(p[1])];
        max = [max[0].max(p[0]), max[1].max(p[1])];
    }
    if min[0] > max[0] {
        return Rect::default();
    }
    Rect {
        x: min[0],
        y: min[1],
        width: max[0] - min[0],
        height: max[1] - min[1],
    }
}

/// Whether `element` may turn: all but the results screen's footer, which stays level
/// (ADR-0301).
fn turns(element: &LayoutElement) -> bool {
    crate::results::parts::Part::of(&element.component).is_none_or(|p| p.can_rotate())
}

/// `p` turned by `degrees` clockwise about `pivot`.
fn turned(p: [f32; 2], pivot: [f32; 2], degrees: f32) -> [f32; 2] {
    Affine::about(pivot, 1.0, degrees.to_radians(), [0.0, 0.0]).apply(p)
}

impl Document {
    /// `elements` as saved, with nothing selected.
    pub fn new(elements: Vec<LayoutElement>, canvas: Canvas) -> Document {
        let ids: Vec<u32> = (0..elements.len() as u32).collect();
        Document {
            canvas,
            next_id: elements.len() as u32,
            id_states: vec![ids.clone()],
            ids,
            holding: false,
            drawn: vec![Drawn::default(); elements.len()],
            states: vec![elements.clone()],
            elements,
            selected: Vec::new(),
            current: 0,
            saved: Some(0),
            drag: None,
            clipboard: Vec::new(),
            clipboard_ids: Vec::new(),
            clipboard_foreign: false,
            copies: 0,
        }
    }

    // ---- What the application feeds in. ----

    /// The canvas changed its size or the interface its scale.
    pub fn set_canvas(&mut self, canvas: Canvas) {
        if self.canvas != canvas {
            // What was drawn is in the old pixels; the next frame gives it anew.
            let k = canvas.unit() / self.canvas.unit();
            let grown = [
                canvas.width / self.canvas.width,
                canvas.height / self.canvas.height,
            ];
            for drawn in &mut self.drawn {
                drawn.size = drawn.size.map(|side| side * k);
                drawn.origin = [drawn.origin[0] * grown[0], drawn.origin[1] * grown[1]];
            }
            self.canvas = canvas;
        }
    }

    /// Element `index` as it was drawn last.
    pub fn set_drawn(&mut self, index: usize, drawn: Drawn) {
        if let Some(slot) = self.drawn.get_mut(index) {
            *slot = drawn;
        }
    }

    // ---- Reading. ----

    /// The number of element `index`, the same wherever it moves in the list.
    pub fn id(&self, index: usize) -> u32 {
        self.ids.get(index).copied().unwrap_or(u32::MAX)
    }

    /// Element `index` as it was drawn last.
    pub fn drawn(&self, index: usize) -> Drawn {
        self.drawn.get(index).copied().unwrap_or_default()
    }

    pub fn canvas(&self) -> Canvas {
        self.canvas
    }

    pub fn elements(&self) -> &[LayoutElement] {
        &self.elements
    }

    pub fn selected(&self) -> &[usize] {
        &self.selected
    }

    pub fn is_selected(&self, index: usize) -> bool {
        self.selected.contains(&index)
    }

    /// Whether the layout differs from the one last saved.
    pub fn is_changed(&self) -> bool {
        self.saved != Some(self.current)
    }

    pub fn can_undo(&self) -> bool {
        self.current > 0
    }

    pub fn can_redo(&self) -> bool {
        self.current + 1 < self.states.len()
    }

    pub fn can_paste(&self) -> bool {
        !self.clipboard.is_empty()
    }

    /// Whether element `index` keeps its anchor when it is moved.
    pub fn is_fixed(&self, index: usize) -> bool {
        self.elements
            .get(index)
            .and_then(|e| e.properties.get(FIXED_ANCHOR))
            .and_then(Value::as_bool)
            .unwrap_or(true)
    }

    /// Where the origin of element `index` is on the canvas.
    pub fn origin(&self, index: usize) -> [f32; 2] {
        let element = &self.elements[index];
        let unit = self.canvas.unit();
        if let Some(attach) = &element.attach {
            if self.drawn[index].size != [0.0; 2] {
                return self.drawn[index].origin;
            }
            // Not drawn yet: near enough from the box it is attached to (ADR-0112).
            let target = self.elements[..index]
                .iter()
                .position(|e| e.component == attach.to);
            if let Some(target) = target {
                let point = point_of(attach.point, self.drawn[target].size);
                return add(
                    self.map(target).apply(point),
                    element.position.map(|p| p * unit),
                );
            }
        }
        add(
            self.canvas.anchor(element.anchor),
            element.position.map(|p| p * unit),
        )
    }

    /// Whether [`Self::origin`] of every element that shows is known: one attached to an
    /// element that was not drawn yet is not.
    pub fn places_known(&self) -> bool {
        self.elements.iter().enumerate().all(|(index, element)| {
            let Some(attach) = element.attach.as_ref().filter(|_| element.visible) else {
                return true;
            };
            let drawn = |i: usize| self.drawn[i].size != [0.0; 2];
            let target = self.elements[..index]
                .iter()
                .position(|e| e.component == attach.to);
            drawn(index) || target.is_none_or(|i| drawn(i) || !self.elements[i].visible)
        })
    }

    /// The map from the box of element `index` to the canvas.
    pub fn map(&self, index: usize) -> Affine {
        let element = &self.elements[index];
        let at = self.origin(index);
        let pivot = point_of(element.origin, self.drawn[index].size);
        let (sin, cos) = element.rotation.to_radians().sin_cos();
        let [sx, sy] = element.scale.map(|s| s * self.canvas.game_scale);
        let (a, b, c, d) = (cos * sx, sin * sx, -sin * sy, cos * sy);
        Affine {
            a,
            b,
            c,
            d,
            tx: at[0] - (a * pivot[0] + c * pivot[1]),
            ty: at[1] - (b * pivot[0] + d * pivot[1]),
        }
    }

    /// The corners of element `index` on the canvas: top left, top right, bottom right,
    /// bottom left of its box.
    pub fn quad(&self, index: usize) -> [[f32; 2]; 4] {
        let map = self.map(index);
        let [w, h] = self.drawn[index].size;
        [[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]].map(|p| map.apply(p))
    }

    /// The upright box around element `index`.
    pub fn bounds(&self, index: usize) -> Rect {
        around(self.quad(index))
    }

    /// The upright box around the selection; `None` with nothing selected.
    pub fn selection_bounds(&self) -> Option<Rect> {
        (!self.selected.is_empty())
            .then(|| around(self.selected.iter().flat_map(|&i| self.quad(i))))
    }

    /// The topmost element with `at` within `slack` pixels of its box.
    pub fn hit(&self, at: [f32; 2], slack: f32) -> Option<usize> {
        self.hit_where(at, slack, |_| true)
    }

    /// [`Self::hit`] among the elements `wanted` accepts.
    pub fn hit_where(
        &self,
        at: [f32; 2],
        slack: f32,
        wanted: impl Fn(usize) -> bool,
    ) -> Option<usize> {
        (0..self.elements.len()).rev().find(|&i| {
            if !wanted(i) {
                return false;
            }
            let [w, h] = self.drawn[i].size;
            if w <= 0.0 || h <= 0.0 {
                return false;
            }
            // In the element's own pixels: the box may be turned and mirrored.
            let map = self.map(i);
            let det = map.a * map.d - map.b * map.c;
            if det == 0.0 {
                return false;
            }
            let [x, y] = [at[0] - map.tx, at[1] - map.ty];
            let local = [(map.d * x - map.c * y) / det, (map.a * y - map.b * x) / det];
            let room = [
                slack / map.a.hypot(map.b).max(1e-6),
                slack / map.c.hypot(map.d).max(1e-6),
            ];
            (0..2).all(|k| local[k] >= -room[k] && local[k] <= [w, h][k] + room[k])
        })
    }

    // ---- Selection. ----

    /// Selects `index` alone, or with `toggle` adds it to or takes it from the selection.
    pub fn select(&mut self, index: usize, toggle: bool) {
        if index >= self.elements.len() {
            return;
        }
        if !toggle {
            self.selected.clear();
            self.selected.push(index);
        } else if let Some(at) = self.selected.iter().position(|&i| i == index) {
            self.selected.remove(at);
        } else {
            self.selected.push(index);
        }
    }

    pub fn select_all(&mut self) {
        self.selected = (0..self.elements.len()).collect();
    }

    pub fn deselect(&mut self) {
        self.selected.clear();
    }

    /// Takes out of the selection what `keep` refuses.
    pub fn retain_selected(&mut self, keep: impl Fn(usize) -> bool) {
        self.selected.retain(|&i| keep(i));
    }

    /// Selects the elements whose boxes touch `area`.
    pub fn select_in(&mut self, area: Rect) {
        self.selected = (0..self.elements.len())
            .filter(|&i| {
                let b = self.bounds(i);
                b.width > 0.0
                    && b.x < area.x + area.width
                    && area.x < b.x + b.width
                    && b.y < area.y + area.height
                    && area.y < b.y + b.height
            })
            .collect();
    }

    // ---- Undo. ----

    /// Keeps the elements as a new state if they changed since the last one.
    fn commit(&mut self) {
        if self.holding
            || (self.states[self.current] == self.elements
                && self.id_states[self.current] == self.ids)
        {
            return;
        }
        self.states.truncate(self.current + 1);
        self.id_states.truncate(self.current + 1);
        self.id_states.push(self.ids.clone());
        if self.saved.is_some_and(|s| s > self.current) {
            self.saved = None;
        }
        self.states.push(self.elements.clone());
        if self.states.len() > MAX_STATES {
            self.states.remove(0);
            self.id_states.remove(0);
            // The state saved may be the one that went.
            self.saved = self.saved.and_then(|s| s.checked_sub(1));
        }
        self.current = self.states.len() - 1;
    }

    fn show_state(&mut self, state: usize) {
        self.drag = None;
        self.current = state;
        self.elements.clone_from(&self.states[state]);
        // What was drawn and what is selected go with their elements, whatever their order.
        let old = std::mem::replace(&mut self.ids, self.id_states[state].clone());
        let place = |id: u32, ids: &[u32]| ids.iter().position(|&i| i == id);
        self.drawn = self
            .ids
            .iter()
            .map(|&id| place(id, &old).map_or(Drawn::default(), |i| self.drawn[i]))
            .collect();
        self.selected = self
            .selected
            .iter()
            .filter_map(|&i| place(old[i], &self.ids))
            .collect();
        self.holding = false;
    }

    pub fn undo(&mut self) {
        if self.drag.is_some() {
            self.show_state(self.current);
        } else if self.can_undo() {
            self.show_state(self.current - 1);
        }
    }

    pub fn redo(&mut self) {
        if self.can_redo() {
            self.show_state(self.current + 1);
        }
    }

    /// Steps until [`Self::end_edit`] are one step of undo (a slider's drag).
    pub fn begin_edit(&mut self) {
        self.holding = true;
    }

    pub fn end_edit(&mut self) {
        if std::mem::take(&mut self.holding) {
            self.commit();
        }
    }

    /// Shows `elements` instead, as one step of undo (revert).
    pub fn replace(&mut self, elements: Vec<LayoutElement>) {
        self.drag = None;
        self.selected.clear();
        self.ids = (0..elements.len())
            .map(|i| self.next_id + i as u32)
            .collect();
        self.next_id += elements.len() as u32;
        self.drawn.resize(elements.len(), Drawn::default());
        self.elements = elements;
        self.commit();
    }

    /// Sets the sprite folder of the element with this [`Self::id`]; `None` takes the
    /// skin's. In the middle of a drag it is one step of undo with it.
    pub fn set_sprite(&mut self, id: u32, folder: Option<String>) {
        let Some(index) = self.ids.iter().position(|&i| i == id) else {
            return;
        };
        if let Some(drag) = &mut self.drag {
            drag.elements[index].sprite.clone_from(&folder);
            self.elements[index].sprite = folder;
        } else {
            self.elements[index].sprite = folder;
            self.commit();
        }
    }

    /// Shows the skin's image `name` in the selected images, as one step of undo.
    pub fn set_image(&mut self, name: &str) {
        self.each(|doc, i| {
            let element = &mut doc.elements[i];
            if is_image(element) {
                element.sprite = None;
                element
                    .properties
                    .insert(SPRITE_NAME.to_owned(), name.into());
            }
        });
    }

    /// Shows the image `name` of the layout's `folder` in the element with this
    /// [`Self::id`].
    pub fn set_own_image(&mut self, id: u32, folder: String, name: &str) {
        let Some(index) = self.ids.iter().position(|&i| i == id) else {
            return;
        };
        self.end_drag();
        let element = &mut self.elements[index];
        element.sprite = Some(folder);
        element
            .properties
            .insert(SPRITE_NAME.to_owned(), name.into());
        self.commit();
    }

    /// Every element's [`Self::id`], in order.
    pub fn ids(&self) -> &[u32] {
        &self.ids
    }

    /// The layout was saved as it was when its elements were `elements` with these `ids`,
    /// and is `written` now: the sprite folders the save made and where a lazer file has its
    /// elements, which every state of undo takes too. What was changed since stays unsaved.
    pub fn mark_saved_as(
        &mut self,
        elements: &[LayoutElement],
        ids: &[u32],
        written: &[LayoutElement],
    ) {
        self.saved = (0..self.states.len())
            .rev()
            .find(|&i| self.id_states[i] == ids && self.states[i] == elements);
        let elements_sent = elements;
        let take = |elements: &mut [LayoutElement], of: &[u32]| {
            for (element, id) in elements.iter_mut().zip(of) {
                let Some(i) = ids.iter().position(|i| i == id) else {
                    continue;
                };
                let (Some(sent), Some(new)) = (elements_sent.get(i), written.get(i)) else {
                    continue;
                };
                // Only a folder the save made: one the player chose or took away stays so.
                if new.sprite != sent.sprite && element.sprite == sent.sprite {
                    element.sprite.clone_from(&new.sprite);
                    // An image has the name it got in the skin.
                    if let Some(name) = new.properties.get(SPRITE_NAME) {
                        element
                            .properties
                            .insert(SPRITE_NAME.to_owned(), name.clone());
                    }
                }
                element.extra.clone_from(&new.extra);
            }
        };
        for (state, of) in self.states.iter_mut().zip(&self.id_states) {
            take(state, of);
        }
        take(&mut self.elements, &self.ids);
        if let Some(drag) = &mut self.drag {
            take(&mut drag.elements, &self.ids);
        }
        take(&mut self.clipboard, &self.clipboard_ids);
    }

    /// The sprites of the pasted element with this [`Self::id`] are in `folder` now: part of
    /// the paste, not a step of undo.
    pub fn bring_sprite(&mut self, id: u32, folder: &str) {
        let give = |elements: &mut [LayoutElement], of: &[u32]| {
            if let Some(i) = of.iter().position(|&i| i == id)
                && let Some(element) = elements.get_mut(i)
                && element.sprite.is_none()
            {
                element.sprite = Some(folder.to_owned());
            }
        };
        for (state, of) in self.states.iter_mut().zip(&self.id_states) {
            give(state, of);
        }
        give(&mut self.elements, &self.ids);
        if let Some(drag) = &mut self.drag {
            give(&mut drag.elements, &self.ids);
        }
    }

    /// Lines the selected elements' boxes up along the box around them all.
    pub fn align(&mut self, to: Align) {
        let Some(all) = self.selection_bounds() else {
            return;
        };
        self.each(|doc, i| {
            let b = doc.bounds(i);
            let delta = match to {
                Align::Left => [all.x - b.x, 0.0],
                Align::Centre => [all.x + all.width / 2.0 - b.x - b.width / 2.0, 0.0],
                Align::Right => [all.x + all.width - b.x - b.width, 0.0],
                Align::Top => [0.0, all.y - b.y],
                Align::Middle => [0.0, all.y + all.height / 2.0 - b.y - b.height / 2.0],
                Align::Bottom => [0.0, all.y + all.height - b.y - b.height],
            };
            if delta != [0.0; 2] {
                let at = add(doc.origin(i), delta);
                doc.place(i, at);
            }
        });
    }

    /// The layout was saved as it is.
    pub fn mark_saved(&mut self) {
        self.saved = Some(self.current);
    }

    // ---- Placing. ----

    /// Puts the origin of element `index` at `at` without changing anything else.
    fn place(&mut self, index: usize, at: [f32; 2]) {
        let unit = self.canvas.unit();
        let from = self.canvas.anchor(self.elements[index].anchor);
        let element = &mut self.elements[index];
        // Placed by the player, it no longer follows another element (ADR-0112).
        element.attach = None;
        element.position = sub(at, from).map(|p| p / unit);
        self.drawn[index].origin = at;
    }

    /// Changes the anchor; the element stays where it is on the canvas.
    fn change_anchor(&mut self, index: usize, anchor: Anchor) {
        let at = self.origin(index);
        self.elements[index].anchor = anchor;
        self.place(index, at);
    }

    /// Changes the point of the element that is placed; it stays where it is.
    fn change_origin(&mut self, index: usize, origin: Anchor) {
        let at = self
            .map(index)
            .apply(point_of(origin, self.drawn[index].size));
        self.elements[index].origin = origin;
        self.place(index, at);
    }

    /// Lazer's closest anchor: the third of the canvas the origin is in, and the point of
    /// the element nearest to that corner of its upright box.
    fn apply_closest(&mut self, index: usize) {
        let closest = self.closest_anchor(index);
        if self.elements[index].anchor != closest {
            self.change_anchor(index, closest);
        }
        let bounds = self.bounds(index);
        let target = add(
            [bounds.x, bounds.y],
            point_of(closest, [bounds.width, bounds.height]),
        );
        let map = self.map(index);
        let size = self.drawn[index].size;
        let distance = |anchor: Anchor| {
            let [dx, dy] = sub(map.apply(point_of(anchor, size)), target);
            dx.hypot(dy)
        };
        let mut best = Anchor::TopLeft;
        for anchor in ANCHORS {
            if distance(anchor) < distance(best) {
                best = anchor;
            }
        }
        if self.elements[index].origin != best {
            self.change_origin(index, best);
        }
    }

    /// The anchor of the third of the canvas the element's origin is in.
    fn closest_anchor(&self, index: usize) -> Anchor {
        let at = self.origin(index);
        let third = |v: f32| {
            if v >= 2.0 / 3.0 {
                2
            } else if v >= 1.0 / 3.0 {
                1
            } else {
                0
            }
        };
        let x = third(at[0] / self.canvas.width);
        let y = third(at[1] / self.canvas.height);
        ANCHORS[3 * y + x]
    }

    // ---- Dragging: begin, any number of steps from where it began, end. ----

    pub fn begin_drag(&mut self) {
        self.drag = Some(Drag {
            elements: self.elements.clone(),
            origins: (0..self.elements.len()).map(|i| self.origin(i)).collect(),
            bounds: self.selection_bounds().unwrap_or_default(),
        });
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Ends the drag as one step of undo.
    pub fn end_drag(&mut self) {
        if self.drag.take().is_some() {
            self.commit();
        }
    }

    /// Back to where the drag began, for its next step.
    fn rewind(&mut self) -> Option<(Vec<[f32; 2]>, Rect)> {
        let drag = self.drag.as_ref()?;
        self.elements.clone_from(&drag.elements);
        for (drawn, origin) in self.drawn.iter_mut().zip(&drag.origins) {
            drawn.origin = *origin;
        }
        Some((drag.origins.clone(), drag.bounds))
    }

    /// Moves the selection by `delta` pixels from where the drag began, drawn to the lines
    /// within `snap` pixels (0: none); returns the lines it met.
    pub fn drag_move(&mut self, delta: [f32; 2], snap: f32) -> [Option<Guide>; 2] {
        let Some((origins, bounds)) = self.rewind() else {
            return [None; 2];
        };
        let moved = Rect {
            x: bounds.x + delta[0],
            y: bounds.y + delta[1],
            ..bounds
        };
        let (shift, guides) = if snap > 0.0 {
            self.snap(moved, snap)
        } else {
            ([0.0; 2], [None; 2])
        };
        let delta = add(delta, shift);
        for k in 0..self.selected.len() {
            let i = self.selected[k];
            self.place(i, add(origins[i], delta));
            if !self.is_fixed(i) {
                self.apply_closest(i);
            }
        }
        guides
    }

    /// How far to shift `moved` so that an edge or its middle meets a line of the canvas or
    /// of another element, the nearest within `reach` on each axis.
    fn snap(&self, moved: Rect, reach: f32) -> ([f32; 2], [Option<Guide>; 2]) {
        let mut best = [(reach, 0.0f32, None::<f32>); 2];
        let spans = [[moved.x, moved.width], [moved.y, moved.height]];
        let mut try_box = |lines: [[f32; 3]; 2]| {
            for axis in 0..2 {
                let [start, length] = spans[axis];
                for line in lines[axis] {
                    for own in [start, start + length / 2.0, start + length] {
                        let off = line - own;
                        if off.abs() < best[axis].0 {
                            best[axis] = (off.abs(), off, Some(line));
                        }
                    }
                }
            }
        };
        let lines = |r: Rect| {
            [
                [r.x, r.x + r.width / 2.0, r.x + r.width],
                [r.y, r.y + r.height / 2.0, r.y + r.height],
            ]
        };
        try_box(lines(Rect {
            x: 0.0,
            y: 0.0,
            width: self.canvas.width,
            height: self.canvas.height,
        }));
        for i in 0..self.elements.len() {
            let b = self.bounds(i);
            if !self.is_selected(i) && b.width > 0.0 && b.height > 0.0 {
                try_box(lines(b));
            }
        }
        (
            [best[0].1, best[1].1],
            [best[0].2.map(Guide::X), best[1].2.map(Guide::Y)],
        )
    }

    /// Scales the selection by dragging its corner `handle` by `delta` pixels: evenly, about
    /// the opposite corner, or about the middle with `centred`. Dragged through, it mirrors.
    pub fn drag_scale(&mut self, handle: Anchor, delta: [f32; 2], centred: bool) {
        let Some((origins, bounds)) = self.rewind() else {
            return;
        };
        if bounds.width <= 0.0 || bounds.height <= 0.0 {
            return;
        }
        let [fx, fy] = handle.fraction();
        let side = [fx * 2.0 - 1.0, fy * 2.0 - 1.0];
        let grow = if centred { 2.0 } else { 1.0 };
        // Corners scale evenly: the two axes' factors averaged, as lazer projects them.
        let x = 1.0 + grow * side[0] * delta[0] / bounds.width;
        let y = 1.0 + grow * side[1] * delta[1] / bounds.height;
        let factor = (x + y) / 2.0;
        // Nothing is left to grab at no size.
        let factor = if factor.abs() < 0.01 {
            0.01f32.copysign(factor)
        } else {
            factor
        };
        let pivot = if centred {
            [
                bounds.x + bounds.width / 2.0,
                bounds.y + bounds.height / 2.0,
            ]
        } else {
            [
                bounds.x + (1.0 - fx) * bounds.width,
                bounds.y + (1.0 - fy) * bounds.height,
            ]
        };
        for k in 0..self.selected.len() {
            let i = self.selected[k];
            let from = sub(origins[i], pivot);
            self.elements[i].scale = self.elements[i].scale.map(|s| s * factor);
            self.place(i, add(pivot, from.map(|v| v * factor)));
        }
    }

    /// Turns the selection by `degrees` from where the drag began: one element about its
    /// origin, several about the middle of them.
    pub fn drag_rotate(&mut self, degrees: f32) {
        let Some((origins, bounds)) = self.rewind() else {
            return;
        };
        let pivot = [
            bounds.x + bounds.width / 2.0,
            bounds.y + bounds.height / 2.0,
        ];
        let alone = self.selected.len() == 1;
        for k in 0..self.selected.len() {
            let i = self.selected[k];
            if !turns(&self.elements[i]) {
                continue;
            }
            let turn = self.elements[i].rotation + degrees;
            self.elements[i].rotation = normal_degrees(turn);
            if !alone {
                self.place(i, turned(origins[i], pivot, degrees));
            }
        }
    }

    // ---- Single steps. ----

    /// Does `edit` to every selected element as one step of undo.
    fn each(&mut self, mut edit: impl FnMut(&mut Document, usize)) {
        for k in 0..self.selected.len() {
            let i = self.selected[k];
            edit(self, i);
        }
        self.commit();
    }

    /// Moves the selection by `delta` layout units (the arrow keys).
    pub fn nudge(&mut self, delta: [f32; 2]) {
        let by = delta.map(|d| d * self.canvas.unit());
        self.each(|doc, i| {
            let at = add(doc.origin(i), by);
            doc.place(i, at);
            if !doc.is_fixed(i) {
                doc.apply_closest(i);
            }
        });
    }

    /// Fixes the anchor of the selection, or with `None` lets it follow the closest.
    pub fn set_anchor(&mut self, anchor: Option<Anchor>) {
        self.each(|doc, i| {
            doc.elements[i]
                .properties
                .insert(FIXED_ANCHOR.to_owned(), Value::Bool(anchor.is_some()));
            match anchor {
                Some(anchor) => doc.change_anchor(i, anchor),
                None => doc.apply_closest(i),
            }
        });
    }

    pub fn set_origin(&mut self, origin: Anchor) {
        self.each(|doc, i| doc.change_origin(i, origin));
    }

    /// Sets the offset from the anchor, layout units.
    pub fn set_position(&mut self, position: [f32; 2]) {
        self.each(|doc, i| {
            let unit = doc.canvas.unit();
            let from = doc.canvas.anchor(doc.elements[i].anchor);
            doc.place(i, add(from, position.map(|p| p * unit)));
        });
    }

    /// Sets how large the selection is, keeping what is mirrored so.
    pub fn set_scale(&mut self, scale: f32) {
        self.each(|doc, i| {
            let element = &mut doc.elements[i];
            element.scale = element.scale.map(|s| scale.abs().copysign(s));
        });
    }

    pub fn set_rotation(&mut self, degrees: f32) {
        self.each(|doc, i| {
            if turns(&doc.elements[i]) {
                doc.elements[i].rotation = normal_degrees(degrees);
            }
        });
    }

    pub fn set_alpha(&mut self, alpha: f32) {
        self.each(|doc, i| doc.elements[i].alpha = alpha.clamp(0.0, 1.0));
    }

    /// Shows or hides element `index` (the layers' eye).
    pub fn set_visible(&mut self, index: usize, visible: bool) {
        if let Some(element) = self.elements.get_mut(index) {
            element.visible = visible;
            self.commit();
        }
    }

    /// Sets property `key` of the selection; `None` takes it away.
    pub fn set_property(&mut self, key: &str, value: Option<&Value>) {
        self.each(|doc, i| {
            let properties = &mut doc.elements[i].properties;
            match value {
                Some(value) => properties.insert(key.to_owned(), value.clone()),
                None => properties.remove(key),
            };
        });
    }

    /// Mirrors the selection about its middle, or the canvas's with `over_canvas`.
    pub fn flip(&mut self, axis: Axis, over_canvas: bool) {
        let Some(bounds) = self.selection_bounds() else {
            return;
        };
        let area = if over_canvas {
            Rect {
                x: 0.0,
                y: 0.0,
                width: self.canvas.width,
                height: self.canvas.height,
            }
        } else {
            bounds
        };
        let k = usize::from(axis == Axis::Vertical);
        let middle = [area.x + area.width / 2.0, area.y + area.height / 2.0][k];
        self.each(|doc, i| {
            // The middle of the element lands across the line; its origin with it.
            let b = doc.bounds(i);
            let mut centre = [b.x + b.width / 2.0, b.y + b.height / 2.0];
            centre[k] = 2.0 * middle - centre[k];
            let element = &mut doc.elements[i];
            element.scale[k] = -element.scale[k];
            element.rotation = normal_degrees(element.rotation - element.rotation % 180.0 * 2.0);
            let b = doc.bounds(i);
            let off = sub(centre, [b.x + b.width / 2.0, b.y + b.height / 2.0]);
            let at = add(doc.origin(i), off);
            doc.place(i, at);
        });
    }

    pub fn reset_position(&mut self) {
        self.set_position([0.0, 0.0]);
    }

    pub fn reset_rotation(&mut self) {
        self.set_rotation(0.0);
    }

    pub fn reset_scale(&mut self) {
        self.each(|doc, i| doc.elements[i].scale = [1.0, 1.0]);
    }

    /// Moves element `from` to place `to` in the drawing order (the layers' drag).
    pub fn reorder(&mut self, from: usize, to: usize) {
        if from >= self.elements.len() || to >= self.elements.len() || from == to {
            return;
        }
        let mut order: Vec<usize> = (0..self.elements.len()).collect();
        let moved = order.remove(from);
        order.insert(to, moved);
        self.arrange(&order);
    }

    /// Draws the selection over everything else, in the order it had.
    pub fn bring_to_front(&mut self) {
        let (chosen, rest) = self.split();
        self.arrange(&[rest, chosen].concat());
    }

    /// Draws the selection under everything else, in the order it had.
    pub fn send_to_back(&mut self) {
        let (chosen, rest) = self.split();
        self.arrange(&[chosen, rest].concat());
    }

    /// The selected elements and the others, each in the drawing order.
    fn split(&self) -> (Vec<usize>, Vec<usize>) {
        (0..self.elements.len()).partition(|&i| self.is_selected(i))
    }

    /// Puts the elements in `order`, given by their indices now; the selection stays on them.
    fn arrange(&mut self, order: &[usize]) {
        // An element is attached to the first of a kind drawn before it (ADR-0112): one that
        // loses it, or would get another, stays where it is on its own.
        let target = |order: &[usize], i: usize| {
            let kind = &self.elements[i].attach.as_ref()?.to;
            order
                .iter()
                .take_while(|&&j| j != i)
                .find(|&&j| self.elements[j].component == *kind)
                .copied()
        };
        let now: Vec<usize> = (0..self.elements.len()).collect();
        let lost: Vec<usize> = order
            .iter()
            .copied()
            .filter(|&i| self.elements[i].attach.is_some() && target(order, i) != target(&now, i))
            .collect();
        for i in lost {
            let at = self.origin(i);
            self.place(i, at);
        }
        self.elements = order.iter().map(|&i| self.elements[i].clone()).collect();
        self.ids = order.iter().map(|&i| self.ids[i]).collect();
        self.drawn = order.iter().map(|&i| self.drawn[i]).collect();
        for chosen in &mut self.selected {
            if let Some(at) = order.iter().position(|i| i == chosen) {
                *chosen = at;
            }
        }
        self.commit();
    }

    pub fn delete(&mut self) {
        let (_, rest) = self.split();
        self.selected.clear();
        self.arrange(&rest);
    }

    pub fn copy(&mut self) {
        if !self.selected.is_empty() {
            let (chosen, _) = self.split();
            self.clipboard = chosen.iter().map(|&i| self.elements[i].clone()).collect();
            self.clipboard_ids = chosen.iter().map(|&i| self.ids[i]).collect();
            self.clipboard_foreign = false;
            self.copies += 1;
        }
    }

    /// Goes up with every copy.
    pub fn copies(&self) -> u64 {
        self.copies
    }

    /// Every sprite folder that undo, redo or a paste may bring back.
    pub fn sprite_folders(&self) -> Vec<String> {
        let clipboard: &[LayoutElement] = match self.clipboard_foreign {
            true => &[],
            false => &self.clipboard,
        };
        let states = self.states.iter().flatten();
        let mut folders: Vec<String> = states
            .chain(&self.elements)
            .chain(clipboard)
            .filter_map(|e| e.sprite.clone())
            .collect();
        folders.sort_unstable();
        folders.dedup();
        folders
    }

    /// What was copied, and whether it came from another layout.
    pub fn clipboard(&self) -> (&[LayoutElement], bool) {
        (&self.clipboard, self.clipboard_foreign)
    }

    /// Takes over what was copied in the layout edited before; `foreign`: another one.
    pub fn set_clipboard(&mut self, elements: Vec<LayoutElement>, foreign: bool) {
        self.clipboard = elements;
        self.clipboard_ids.clear();
        self.clipboard_foreign = foreign;
    }

    pub fn cut(&mut self) {
        self.copy();
        self.delete();
    }

    /// Puts a new element on top.
    fn push(&mut self, element: LayoutElement) {
        self.elements.push(element);
        self.drawn.push(Drawn::default());
        self.ids.push(self.next_id);
        self.next_id += 1;
    }

    /// Adds what was copied on top and selects it.
    pub fn paste(&mut self) {
        let first = self.elements.len();
        for mut element in self.clipboard.clone() {
            // What it was attached to may be gone, or be another one by now.
            element.attach = None;
            self.push(element);
        }
        self.selected = (first..self.elements.len()).collect();
        self.commit();
    }

    pub fn duplicate(&mut self) {
        if !self.selected.is_empty() {
            self.copy();
            self.paste();
        }
    }

    /// Adds `element` with its middle at `at`, or in the middle of the canvas, following the
    /// closest anchor, and selects it.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Overlays/SkinEditor/SkinEditor.cs (Import)
    pub fn add_at(&mut self, mut element: LayoutElement, at: Option<[f32; 2]>) {
        self.end_drag();
        element.anchor = Anchor::TopLeft;
        element.origin = Anchor::Centre;
        element.attach = None;
        self.push(element);
        let index = self.elements.len() - 1;
        self.selected = vec![index];
        let middle = [self.canvas.width / 2.0, self.canvas.height / 2.0];
        self.place(index, at.unwrap_or(middle));
        // Its size is not known yet: the origin stays in its middle.
        let closest = self.closest_anchor(index);
        self.change_anchor(index, closest);
        self.elements[index]
            .properties
            .insert(FIXED_ANCHOR.to_owned(), Value::Bool(false));
        self.commit();
    }

    /// Adds `element` where lazer's editor puts a new component, the middle of the canvas,
    /// hanging from it, following the closest anchor, and selects it.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Overlays/SkinEditor/SkinEditor.cs (placeComponent)
    pub fn add(&mut self, mut element: LayoutElement) {
        element.anchor = Anchor::TopCentre;
        element.origin = Anchor::TopCentre;
        element.position = [0.0, self.canvas.height / 2.0 / self.canvas.unit()];
        element.attach = None;
        element
            .properties
            .insert(FIXED_ANCHOR.to_owned(), Value::Bool(false));
        self.push(element);
        self.selected = vec![self.elements.len() - 1];
        self.commit();
    }
}

/// `degrees` in -180..=180.
fn normal_degrees(degrees: f32) -> f32 {
    let turned = degrees.rem_euclid(360.0);
    if turned > 180.0 {
        turned - 360.0
    } else {
        turned
    }
}

#[cfg(test)]
mod tests;
