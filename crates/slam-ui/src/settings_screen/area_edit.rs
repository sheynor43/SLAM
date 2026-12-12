//! The maths of the interactive tablet-area editor (ADR-0213): which part of the area a
//! point is on, and what a drag of that part does. Pure functions in surface units (the
//! tablet's millimetres): the surface has its origin at its top-left, X to the right, Y down;
//! the area is a rectangle of `size` about `centre`, turned `rotation_deg` degrees clockwise
//! on screen. Nothing here looks at pixels or allocates.

use super::AreaPreview;

/// The smallest side an area can be dragged to, in surface units.
pub const MIN_SIDE: f32 = 1.0;

/// The part of the area a drag takes hold of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    /// The inside: the drag moves the area.
    Body,
    /// A corner: the drag resizes the area about the opposite corner. Bit 0 is set for a
    /// corner on the right, bit 1 for one at the bottom: 0 top-left, 1 top-right,
    /// 2 bottom-left, 3 bottom-right.
    Corner(u8),
}

/// What a drag changes: the area's size and centre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AreaEdit {
    pub size: [f32; 2],
    pub centre: [f32; 2],
}

impl AreaEdit {
    /// The edit that leaves `area` as it is.
    pub fn of(area: &AreaPreview) -> AreaEdit {
        AreaEdit {
            size: area.size,
            centre: area.centre,
        }
    }
}

/// `v` turned `deg` degrees clockwise on screen (y down).
pub fn rotate(v: [f32; 2], deg: f32) -> [f32; 2] {
    let (s, c) = deg.to_radians().sin_cos();
    [v[0] * c - v[1] * s, v[0] * s + v[1] * c]
}

/// The sign of a corner on each axis: -1 left/top, +1 right/bottom.
fn sign(corner: u8) -> [f32; 2] {
    [
        if corner & 1 != 0 { 1.0 } else { -1.0 },
        if corner & 2 != 0 { 1.0 } else { -1.0 },
    ]
}

/// Where corner `corner` of `area` is on the surface.
pub fn corner_at(area: &AreaPreview, corner: u8) -> [f32; 2] {
    let s = sign(corner);
    let local = [s[0] * area.size[0] / 2.0, s[1] * area.size[1] / 2.0];
    let turned = rotate(local, area.rotation_deg);
    [area.centre[0] + turned[0], area.centre[1] + turned[1]]
}

/// What `point` is on: a corner within `radius` of one (the nearest), else the inside, else
/// nothing.
pub fn hit(area: &AreaPreview, point: [f32; 2], radius: f32) -> Option<Handle> {
    let nearest = (0..4_u8)
        .map(|c| {
            let at = corner_at(area, c);
            (c, (at[0] - point[0]).hypot(at[1] - point[1]))
        })
        .filter(|(_, d)| *d <= radius)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((corner, _)) = nearest {
        return Some(Handle::Corner(corner));
    }
    let local = rotate(
        [point[0] - area.centre[0], point[1] - area.centre[1]],
        -area.rotation_deg,
    );
    (local[0].abs() <= area.size[0] / 2.0 && local[1].abs() <= area.size[1] / 2.0)
        .then_some(Handle::Body)
}

/// Half the width and height of the box that holds the turned rectangle.
fn half_extent(size: [f32; 2], rotation_deg: f32) -> [f32; 2] {
    let (s, c) = rotation_deg.to_radians().sin_cos();
    let (s, c) = (s.abs(), c.abs());
    [
        (c * size[0] + s * size[1]) / 2.0,
        (s * size[0] + c * size[1]) / 2.0,
    ]
}

/// `size` and `centre` brought inside `surface`: the box that holds the turned rectangle is
/// scaled down (keeping the proportions) when it is bigger than the surface, then moved in.
pub fn fit(size: [f32; 2], centre: [f32; 2], rotation_deg: f32, surface: [f32; 2]) -> AreaEdit {
    let mut size = size;
    let mut half = half_extent(size, rotation_deg);
    let over = (surface[0] / (2.0 * half[0])).min(surface[1] / (2.0 * half[1]));
    if over.is_finite() && over < 1.0 {
        size = [size[0] * over, size[1] * over];
        half = half_extent(size, rotation_deg);
    }
    let clamp = |c: f32, h: f32, s: f32| c.clamp(h.min(s / 2.0), (s - h).max(s / 2.0));
    AreaEdit {
        size,
        centre: [
            clamp(centre[0], half[0], surface[0]),
            clamp(centre[1], half[1], surface[1]),
        ],
    }
}

/// The area `start` moved by `delta` (surface units), kept inside the surface.
pub fn drag_body(start: &AreaPreview, delta: [f32; 2]) -> AreaEdit {
    // Only the place is clamped: a move never shrinks an area (one bigger than the surface
    // stays as it is, centred).
    let half = half_extent(start.size, start.rotation_deg);
    let clamp = |c: f32, h: f32, s: f32| c.clamp(h.min(s / 2.0), (s - h).max(s / 2.0));
    AreaEdit {
        size: start.size,
        centre: [
            clamp(start.centre[0] + delta[0], half[0], start.surface[0]),
            clamp(start.centre[1] + delta[1], half[1], start.surface[1]),
        ],
    }
}

/// The area `start` with `corner` dragged to `pointer` (a surface point), the opposite
/// corner fixed. `lock` is a width over height to keep (the screen's proportions). A side
/// never goes under [`MIN_SIDE`]; an unturned area stays inside the surface exactly, a
/// turned one by its holding box.
pub fn drag_corner(
    start: &AreaPreview,
    corner: u8,
    pointer: [f32; 2],
    lock: Option<f32>,
) -> AreaEdit {
    let s = sign(corner);
    let [w, h] = start.size;
    // Work in the area's own frame: origin at its centre, axes along its sides.
    let local = rotate(
        [pointer[0] - start.centre[0], pointer[1] - start.centre[1]],
        -start.rotation_deg,
    );
    let fixed = [-s[0] * w / 2.0, -s[1] * h / 2.0];
    let mut nw = ((local[0] - fixed[0]) * s[0]).max(MIN_SIDE);
    let mut nh = ((local[1] - fixed[1]) * s[1]).max(MIN_SIDE);
    let upright = start.rotation_deg.rem_euclid(360.0) == 0.0;
    // How far the moving corner may go before it leaves the surface (unturned only).
    let room = |axis: usize| {
        let at = start.centre[axis] + fixed[axis];
        if s[axis] > 0.0 {
            start.surface[axis] - at
        } else {
            at
        }
    };
    let (max_w, max_h) = if upright {
        (room(0).max(MIN_SIDE), room(1).max(MIN_SIDE))
    } else {
        (f32::INFINITY, f32::INFINITY)
    };
    match lock.filter(|a| a.is_finite() && *a > 0.0) {
        Some(a) => {
            nw = nw.max(nh * a).min(max_w).min(max_h * a);
            nh = nw / a;
            // The lock may push the height under the least side: grow both.
            if nh < MIN_SIDE {
                nh = MIN_SIDE;
                nw = (nh * a).min(max_w);
                nh = nw / a;
            }
        }
        None => {
            nw = nw.min(max_w);
            nh = nh.min(max_h);
        }
    }
    let shift = rotate(
        [fixed[0] + s[0] * nw / 2.0, fixed[1] + s[1] * nh / 2.0],
        start.rotation_deg,
    );
    let centre = [start.centre[0] + shift[0], start.centre[1] + shift[1]];
    if upright {
        AreaEdit {
            size: [nw, nh],
            centre,
        }
    } else {
        fit([nw, nh], centre, start.rotation_deg, start.surface)
    }
}

/// The proportions of `size` as a common screen ratio ("16:9"), when within 1 % of one;
/// `None` for others (and for a side without length).
pub fn aspect(size: [f32; 2]) -> Option<(u32, u32)> {
    if !(size[0] > 0.0 && size[1] > 0.0 && size[0].is_finite() && size[1].is_finite()) {
        return None;
    }
    const COMMON: [(u32, u32); 7] = [(16, 9), (16, 10), (4, 3), (5, 4), (3, 2), (21, 9), (1, 1)];
    let ratio = size[0] / size[1];
    COMMON
        .into_iter()
        .find(|(a, b)| (ratio - *a as f32 / *b as f32).abs() < 0.01 * *a as f32 / *b as f32)
}

/// Writes the proportions of `size` for the area's corner: a common ratio, else the
/// ratio to one with two decimals ("1.40:1", or "1:1.40" for a tall area).
pub fn write_aspect(size: [f32; 2], out: &mut impl std::fmt::Write) {
    if let Some((a, b)) = aspect(size) {
        let _ = write!(out, "{a}:{b}");
    } else if size[0] > 0.0 && size[1] > 0.0 {
        if size[0] >= size[1] {
            let _ = write!(out, "{:.2}:1", size[0] / size[1]);
        } else {
            let _ = write!(out, "1:{:.2}", size[1] / size[0]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(rot: f32) -> AreaPreview {
        AreaPreview {
            surface: [152.0, 95.0],
            centre: [76.0, 47.5],
            size: [60.0, 30.0],
            rotation_deg: rot,
        }
    }

    #[test]
    fn moving_is_clamped_to_the_surface() {
        let a = area(0.0);
        let e = drag_body(&a, [10.0, 5.0]);
        assert_eq!(e.centre, [86.0, 52.5]);
        let e = drag_body(&a, [1000.0, -1000.0]);
        assert_eq!(e.centre, [152.0 - 30.0, 15.0]);
        assert_eq!(e.size, a.size);
    }

    #[test]
    fn a_turned_area_stays_inside_by_its_holding_box() {
        let a = area(90.0);
        // Turned a quarter, it is 30 wide and 60 high on the surface.
        let e = drag_body(&a, [-1000.0, 1000.0]);
        assert!((e.centre[0] - 15.0).abs() < 1e-3);
        assert!((e.centre[1] - (95.0 - 30.0)).abs() < 1e-3);
    }

    #[test]
    fn a_corner_resizes_about_the_opposite_one() {
        let a = area(0.0);
        let fixed = corner_at(&a, 0);
        let e = drag_corner(&a, 3, [120.0, 70.0], None);
        let moved = AreaPreview {
            size: e.size,
            centre: e.centre,
            ..a
        };
        assert_eq!(corner_at(&moved, 0), fixed);
        let br = corner_at(&moved, 3);
        assert!((br[0] - 120.0).abs() < 1e-3 && (br[1] - 70.0).abs() < 1e-3);
    }

    #[test]
    fn a_corner_cannot_leave_the_surface_nor_cross_the_opposite_one() {
        let a = area(0.0);
        let e = drag_corner(&a, 3, [1000.0, 1000.0], None);
        let moved = AreaPreview {
            size: e.size,
            centre: e.centre,
            ..a
        };
        assert_eq!(corner_at(&moved, 3), [152.0, 95.0]);
        let e = drag_corner(&a, 3, [0.0, 0.0], None);
        assert_eq!(e.size, [MIN_SIDE, MIN_SIDE]);
    }

    #[test]
    fn a_lock_keeps_the_proportions_inside_the_surface() {
        let a = area(0.0);
        let lock = 16.0 / 9.0;
        for p in [[120.0, 70.0], [1000.0, 60.0], [100.0, 1000.0], [90.0, 50.0]] {
            let e = drag_corner(&a, 3, p, Some(lock));
            assert!((e.size[0] / e.size[1] - lock).abs() < 1e-3, "{p:?} {e:?}");
            let moved = AreaPreview {
                size: e.size,
                centre: e.centre,
                ..a
            };
            let br = corner_at(&moved, 3);
            assert!(br[0] <= 152.001 && br[1] <= 95.001, "{p:?} {br:?}");
        }
    }

    #[test]
    fn hits_prefer_a_corner_then_the_inside() {
        let a = area(0.0);
        assert_eq!(hit(&a, [46.0, 32.5], 3.0), Some(Handle::Corner(0)));
        assert_eq!(hit(&a, [76.0, 47.5], 3.0), Some(Handle::Body));
        assert_eq!(hit(&a, [5.0, 5.0], 3.0), None);
        // Turned a quarter, the first corner is where the unturned bottom-left was.
        let t = area(90.0);
        let at = corner_at(&t, 0);
        assert_eq!(hit(&t, at, 1.0), Some(Handle::Corner(0)));
    }

    #[test]
    fn a_move_keeps_the_size_of_an_area_bigger_than_the_surface() {
        let a = AreaPreview {
            size: [200.0, 120.0],
            ..area(0.0)
        };
        let e = drag_body(&a, [30.0, 10.0]);
        assert_eq!(e.size, a.size);
        assert_eq!(e.centre, [76.0, 47.5]);
    }

    #[test]
    fn a_lock_at_the_least_side_stays_inside_the_surface() {
        // A corner dragged to nothing next to the surface's edge with a wide lock.
        let a = AreaPreview {
            surface: [20.0, 50.0],
            centre: [10.0, 25.0],
            size: [10.0, 10.0],
            rotation_deg: 0.0,
        };
        let e = drag_corner(&a, 3, [5.0, 5.0], Some(30.0));
        assert!(
            e.size[0] <= 20.0 + 1e-3 && e.centre[0] + e.size[0] / 2.0 <= 20.0 + 1e-3,
            "{e:?}"
        );
    }

    #[test]
    fn proportions_read_as_common_ratios() {
        assert_eq!(aspect([160.0, 90.0]), Some((16, 9)));
        assert_eq!(aspect([62.4, 35.1]), Some((16, 9)));
        assert_eq!(aspect([50.0, 20.0]), None);
        assert_eq!(aspect([0.0, 3.0]), None);
        let text = |size| {
            let mut out = String::new();
            write_aspect(size, &mut out);
            out
        };
        assert_eq!(text([60.0, 43.0]), "1.40:1");
        assert_eq!(text([43.0, 60.0]), "1:1.40");
        assert_eq!(text([64.0, 36.0]), "16:9");
        assert_eq!(text([0.0, 1.0]), "");
    }
}
