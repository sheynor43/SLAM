//! The plate of the selected mods over the footer's Mods button (ADR-0324): their signs, "+N"
//! for those that do not fit and the score multiplier. It rises out of the footer with the
//! first mod; a mod coming or going opens or closes its place, so the plate grows and shrinks
//! with what it holds.

use std::fmt::Write as _;

use slam_render::Color;

use super::ModColumns;
use super::mod_select::{MAX_COLUMNS, ModSelectSnapshot, TileDetail, push_multiplier};
use super::view::push_detail;
use crate::anim::{Towards, ease_in_out_cubic};
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter};
use crate::theme::{Animations, Theme, faded};

/// Most signs the plate shows at once; the rest are in "+N".
pub(super) const MOST: usize = 6;
/// The signs shown and those still going.
const SLOTS: usize = MOST * 2;

type Tile = (usize, usize);

const EASE: fn(f32) -> f32 = ease_in_out_cubic;

/// One sign with a place on the plate.
struct Slot {
    tile: Option<Tile>,
    detail: TileDetail,
    acronym: Line,
    /// The setting after the acronym ("1.20x"), kept while it goes.
    text: Line,
    /// How much of its place is open, and of its setting's.
    open: Towards,
    with_detail: Towards,
}

/// A text with a place that opens and closes.
struct Tail {
    text: Line,
    open: Towards,
}

/// The sizes of the plate at a scale, pixels.
#[derive(Clone, Copy)]
struct Sizes {
    sign: f32,
    sign_pad: f32,
    gap: f32,
    pad: f32,
}

impl Sizes {
    fn new(theme: &Theme, scale: f32) -> Sizes {
        let m = &theme.song_mock;
        Sizes {
            sign: m.button_height * 0.62 * scale,
            sign_pad: 8.0 * scale,
            gap: m.plate_gap * scale,
            pad: m.plate_pad * scale,
        }
    }

    /// The width of a sign, with `detail` of its setting `width` wide.
    fn sign_width(&self, acronym: f32, width: f32, detail: f32) -> f32 {
        acronym + 2.0 * self.sign_pad + (self.gap + width) * detail
    }
}

/// A sign as it shows at a moment.
struct Sign<'a> {
    acronym: &'a Line,
    column: usize,
    setting: &'a Line,
    open: f32,
    with_setting: f32,
}

impl Sign<'_> {
    fn width(&self, sizes: &Sizes) -> f32 {
        sizes.sign_width(
            self.acronym.layout.width(),
            self.setting.layout.width(),
            self.with_setting,
        )
    }
}

/// What the plate draws with.
pub(super) struct PlatePainter<'a> {
    /// The plate's own shape.
    pub panel: &'a mut dyn FnMut(&Rect, Color),
    pub sign: &'a mut dyn FnMut(&Rect, Color, f32),
    pub text: &'a mut dyn FnMut(&Line, f32, f32, Color),
}

/// The plate on the draw side.
pub(super) struct ModsPlate {
    slots: [Slot; SLOTS],
    more: Tail,
    multiplier: Line,
    /// The plate itself, 0 under the footer's edge to 1 up.
    level: Towards,
    shown_for: Option<Key>,
}

/// What the plate shows: the active tiles, their settings, the multiplier and the room.
type Key = ([u32; MAX_COLUMNS], super::mod_select::TileDetails, u64, u32);

impl ModsPlate {
    pub fn new() -> ModsPlate {
        ModsPlate {
            slots: std::array::from_fn(|_| Slot {
                tile: None,
                detail: TileDetail::None,
                acronym: Line::with_capacity(4, 1),
                text: Line::with_capacity(16, 1),
                open: Towards::default(),
                with_detail: Towards::default(),
            }),
            more: Tail {
                text: Line::with_capacity(8, 1),
                open: Towards::default(),
            },
            multiplier: Line::with_capacity(12, 1),
            level: Towards::default(),
            shown_for: None,
        }
    }

    /// Goes on from where `old` was: the view was made anew, for another language or scale.
    pub fn carry(&mut self, old: &ModsPlate) {
        for (slot, old) in self.slots.iter_mut().zip(&old.slots) {
            slot.tile = old.tile;
            slot.detail = old.detail;
            slot.open = old.open;
            slot.with_detail = old.with_detail;
            for (line, old) in [
                (&mut slot.acronym, &old.acronym),
                (&mut slot.text, &old.text),
            ] {
                line.text.clear();
                line.text.push_str(&old.text);
            }
        }
        self.more.text.text.clear();
        self.more.text.text.push_str(&old.more.text.text);
        self.more.open = old.more.open;
        self.multiplier.text.clear();
        self.multiplier.text.push_str(&old.multiplier.text);
        self.level = old.level;
        self.shown_for = None;
    }

    pub fn lines(&self) -> impl Iterator<Item = &Line> {
        self.slots
            .iter()
            .flat_map(|slot| [&slot.acronym, &slot.text])
            .chain([&self.more.text, &self.multiplier])
    }

    /// The next refresh lays the texts out again, in other sizes.
    pub fn stale(&mut self) {
        self.shown_for = None;
    }

    /// Goes on to the selection of `mods`, in `room` pixels at most. `columns`:
    /// their acronyms. Does not allocate.
    #[allow(clippy::too_many_arguments)]
    pub fn refresh(
        &mut self,
        ts: &mut Typesetter,
        mods: &ModSelectSnapshot,
        columns: &ModColumns,
        room: f32,
        theme: &Theme,
        scale: f32,
        now_ns: u64,
    ) {
        let key = (
            mods.active,
            mods.details,
            mods.total_multiplier.to_bits(),
            room.to_bits(),
        );
        if self.shown_for == Some(key) {
            return;
        }
        // The first selection stands as it is: nothing was there before it.
        let again = self.shown_for.is_none();
        let first = again && self.slots.iter().all(|s| s.tile.is_none());
        self.shown_for = Some(key);
        let (fade, place) = times(theme);
        let (small, face) = faces(theme, scale);
        if again {
            for slot in &mut self.slots {
                ts.lay_out_face(&mut slot.acronym, face);
                ts.lay_out_face(&mut slot.text, small);
            }
            ts.lay_out_face(&mut self.more.text, face);
            ts.lay_out_face(&mut self.multiplier, face);
        }
        let count: usize = mods.active.iter().map(|a| a.count_ones() as usize).sum();
        if count == 0 {
            // It goes down with what it holds.
            self.level.aim(0.0, now_ns, fade, EASE);
            return;
        }
        // The places that closed are free, all of them once the plate is down.
        let down = self.level.at(now_ns, fade, EASE) <= 0.0;
        for slot in &mut self.slots {
            if down || slot.open.at(now_ns, place, EASE) <= 0.0 {
                slot.tile = None;
            }
        }
        let fresh = self.slots.iter().all(|s| s.tile.is_none());
        self.multiplier.text.clear();
        self.multiplier.text.push('\u{d7}');
        push_multiplier(&mut self.multiplier.text, mods.total_multiplier);
        // As the mod panel has it: the sign first, no "x" after.
        self.multiplier.text.pop();
        ts.lay_out_face(&mut self.multiplier, face);
        // The signs that are there go unless they are found again.
        let mut kept = [false; SLOTS];
        let sizes = Sizes::new(theme, scale);
        // The widest "+N", and the multiplier, always have their room.
        let tails = self.multiplier.layout.width()
            + self.multiplier.layout.height() * 1.6
            + 2.0 * sizes.gap;
        let mut left = room - 2.0 * sizes.pad - tails;
        let mut shown = 0;
        let mut wanted = [None; MOST];
        let tiles = mods.active.iter().enumerate().flat_map(|(column, &flags)| {
            (0..u32::BITS as usize)
                .filter(move |&index| flags >> index & 1 != 0)
                .map(move |index| (column, index))
        });
        for (slot, tile) in wanted.iter_mut().zip(tiles) {
            *slot = Some(tile);
        }
        for tile in wanted.into_iter().flatten() {
            let Some(acronym) = columns[tile.0].get(tile.1) else {
                continue;
            };
            let found = self.slots.iter().position(|s| s.tile == Some(tile));
            // A free place, or the one of a sign that is going: there are twice as many as
            // signs to show.
            let at = found
                .or_else(|| self.slots.iter().position(|s| s.tile.is_none()))
                .or_else(|| self.slots.iter().position(|s| !wanted.contains(&s.tile)));
            let Some(at) = at else { break };
            let slot = &mut self.slots[at];
            let detail = mods.details[tile.0][tile.1];
            let (had, open) = if found.is_some() {
                (slot.detail, slot.open)
            } else {
                (TileDetail::None, Towards::rest(0.0, now_ns))
            };
            if detail != TileDetail::None && (found.is_none() || had != detail) {
                slot.text.text.clear();
                push_detail(&mut slot.text.text, detail);
                // `push_detail` leads with the space that follows an acronym.
                if slot.text.text.starts_with(' ') {
                    slot.text.text.remove(0);
                }
                ts.lay_out_face(&mut slot.text, small);
            }
            if slot.acronym.text != *acronym {
                slot.acronym.text.clear();
                slot.acronym.text.push_str(acronym);
                ts.lay_out_face(&mut slot.acronym, face);
            }
            let with = f32::from(u8::from(detail != TileDetail::None));
            let width =
                sizes.sign_width(slot.acronym.layout.width(), slot.text.layout.width(), with);
            if shown > 0 && width > left {
                break;
            }
            left -= width + sizes.gap;
            slot.tile = Some(tile);
            slot.detail = detail;
            slot.open = open;
            if fresh {
                slot.open = Towards::rest(1.0, now_ns);
            }
            if found.is_none() {
                slot.with_detail = Towards::rest(with, now_ns);
            }
            slot.open.aim(1.0, now_ns, place, EASE);
            slot.with_detail.aim(with, now_ns, place, EASE);
            kept[at] = true;
            shown += 1;
        }
        for (slot, _) in self.slots.iter_mut().zip(kept).filter(|(_, kept)| !kept) {
            slot.open.aim(0.0, now_ns, place, EASE);
        }
        let hidden = count - shown;
        if hidden > 0 {
            self.more.text.text.clear();
            let _ = write!(self.more.text.text, "+{hidden}");
            ts.lay_out_face(&mut self.more.text, face);
        }
        let more = f32::from(u8::from(hidden > 0));
        if fresh {
            self.more.open = Towards::rest(more, now_ns);
        }
        self.more.open.aim(more, now_ns, place, EASE);
        if first {
            self.level = Towards::rest(1.0, now_ns);
        }
        self.level.aim(1.0, now_ns, fade, EASE);
    }

    /// How far up the plate is at `now_ns`, 0 to 1.
    pub fn level(&self, now_ns: u64, theme: &Theme) -> f32 {
        self.level.at(now_ns, times(theme).0, EASE)
    }

    /// The signs with a place at `now_ns`, in the order of their tiles.
    fn open(&self, now_ns: u64, theme: &Theme) -> impl Iterator<Item = Sign<'_>> {
        let (_, place) = times(theme);
        let mut order: [Option<(Tile, usize)>; SLOTS] =
            std::array::from_fn(|i| self.slots[i].tile.map(|tile| (tile, i)));
        order.sort_unstable();
        order.into_iter().flatten().filter_map(move |(tile, i)| {
            let slot = &self.slots[i];
            let open = slot.open.at(now_ns, place, EASE);
            (open > 0.0).then_some(Sign {
                acronym: &slot.acronym,
                column: tile.0,
                setting: &slot.text,
                open,
                with_setting: slot.with_detail.at(now_ns, place, EASE),
            })
        })
    }

    /// The plate's width at `now_ns`.
    fn width(&self, theme: &Theme, scale: f32, now_ns: u64) -> f32 {
        let (_, place) = times(theme);
        let sizes = Sizes::new(theme, scale);
        let signs: f32 = self
            .open(now_ns, theme)
            .map(|sign| (sign.width(&sizes) + sizes.gap) * sign.open)
            .sum();
        let more =
            (self.more.text.layout.width() + sizes.gap) * self.more.open.at(now_ns, place, EASE);
        2.0 * sizes.pad + signs + more + self.multiplier.layout.width()
    }

    /// Draws the plate on the edge `bottom` over the button that starts at `x`; what is below
    /// the edge is for the caller to cut.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        p: &mut PlatePainter<'_>,
        [x, bottom]: [f32; 2],
        theme: &Theme,
        scale: f32,
        now_ns: u64,
    ) {
        let level = self.level(now_ns, theme);
        if level <= 0.0 {
            return;
        }
        let m = &theme.song_mock;
        let (_, place) = times(theme);
        let sizes = Sizes::new(theme, scale);
        let height = m.plate_height * scale;
        // Out of the footer; without full animations it only fades.
        let (down, alpha) = match theme.animations {
            Animations::Full => ((1.0 - level) * height, 1.0),
            Animations::Reduced | Animations::Off => (0.0, level),
        };
        let area = Rect {
            x,
            y: bottom - height + down,
            width: self.width(theme, scale, now_ns),
            height,
        };
        // Its lower corners are under the edge.
        (p.panel)(
            &Rect {
                height: height + m.plate_radius * scale,
                ..area
            },
            faded(
                Color {
                    a: 1.0,
                    ..theme.bg[0]
                },
                alpha,
            ),
        );
        let centre = area.y + height / 2.0;
        let mut x = area.x + sizes.pad;
        for sign in self.open(now_ns, theme) {
            let width = sign.width(&sizes);
            let (column, open) = (sign.column, sign.open);
            let ink = crate::mod_sign::ink(theme, column);
            let alpha = alpha * open;
            (p.sign)(
                &Rect {
                    x,
                    y: centre - sizes.sign / 2.0,
                    width,
                    height: sizes.sign,
                },
                faded(crate::mod_sign::plate(theme, column), alpha),
                crate::mod_sign::radius(sizes.sign) / scale,
            );
            (p.text)(sign.acronym, x + sizes.sign_pad, centre, faded(ink, alpha));
            if sign.with_setting > 0.0 {
                (p.text)(
                    sign.setting,
                    x + sizes.sign_pad + sign.acronym.layout.width() + sizes.gap,
                    centre,
                    faded(ink, 0.8 * alpha * sign.with_setting),
                );
            }
            x += (width + sizes.gap) * open;
        }
        let more = self.more.open.at(now_ns, place, EASE);
        if more > 0.0 {
            (p.text)(
                &self.more.text,
                x,
                centre,
                faded(theme.text, 0.62 * alpha * more),
            );
            x += (self.more.text.layout.width() + sizes.gap) * more;
        }
        (p.text)(&self.multiplier, x, centre, faded(theme.text, alpha));
    }
}

/// How long the plate, and the places on it, take.
fn times(theme: &Theme) -> (u64, u64) {
    let ns = Theme::ns(theme.mods_plate_ms);
    match theme.animations {
        Animations::Full => (ns, ns),
        Animations::Reduced | Animations::Off => (ns, 1),
    }
}

/// The faces of a sign's setting, and of the acronyms and the plate's numbers.
fn faces(theme: &Theme, scale: f32) -> (crate::menu::view::Face, crate::menu::view::Face) {
    (
        theme.semibold_face(theme.song_mock.key_font * scale),
        theme.heading_face(theme.song_mock.plate_font * scale),
    )
}

#[cfg(test)]
mod tests;
