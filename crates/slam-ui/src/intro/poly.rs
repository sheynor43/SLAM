//! Small convex polygons cut by lines, without allocating: what the rifts leave of the
//! window, and the halves of a chopped word (ADR-0256).

/// A corner: where it is, its texture coordinates, and a weight between two colours.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Corner {
    pub at: [f32; 2],
    pub uv: [f32; 2],
    pub shade: f32,
}

/// Most corners a [`Poly`] holds: a quad cut by every line of the intro (each cut adds one).
const MAX_CORNERS: usize = 12;

/// A convex polygon, corners in order.
#[derive(Clone, Copy, Debug)]
pub(super) struct Poly {
    corners: [Corner; MAX_CORNERS],
    len: usize,
}

impl Poly {
    pub fn quad(corners: [Corner; 4]) -> Poly {
        let mut poly = Poly {
            corners: [Corner::default(); MAX_CORNERS],
            len: 4,
        };
        poly.corners[..4].copy_from_slice(&corners);
        poly
    }

    pub fn corners(&self) -> &[Corner] {
        &self.corners[..self.len]
    }

    /// The part on the side of the line through `point` that `normal` points to; `None` when
    /// nothing is left.
    pub fn cut(&self, point: [f32; 2], normal: [f32; 2]) -> Option<Poly> {
        let side = |c: &Corner| (c.at[0] - point[0]) * normal[0] + (c.at[1] - point[1]) * normal[1];
        let mut out = Poly {
            corners: [Corner::default(); MAX_CORNERS],
            len: 0,
        };
        let corners = self.corners();
        for (i, corner) in corners.iter().enumerate() {
            let next = &corners[(i + 1) % corners.len()];
            let (here, there) = (side(corner), side(next));
            if here >= 0.0 {
                out.push(*corner);
            }
            if (here >= 0.0) != (there >= 0.0) {
                out.push(lerp(corner, next, here / (here - there)));
            }
        }
        (out.len >= 3).then_some(out)
    }

    /// Full polygons drop further corners: not reached with four rifts.
    fn push(&mut self, corner: Corner) {
        if let Some(slot) = self.corners.get_mut(self.len) {
            *slot = corner;
            self.len += 1;
        }
    }

    /// The polygon as quads fanned out from its first corner; a triangle repeats a corner.
    pub fn quads(&self) -> impl Iterator<Item = [Corner; 4]> + '_ {
        let c = self.corners();
        (1..c.len().saturating_sub(1))
            .step_by(2)
            .map(move |i| [c[0], c[i], c[i + 1], c[(i + 2).min(c.len() - 1)]])
    }
}

fn lerp(a: &Corner, b: &Corner, k: f32) -> Corner {
    let m = |a: f32, b: f32| a + (b - a) * k;
    Corner {
        at: [m(a.at[0], b.at[0]), m(a.at[1], b.at[1])],
        uv: [m(a.uv[0], b.uv[0]), m(a.uv[1], b.uv[1])],
        shade: m(a.shade, b.shade),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit() -> Poly {
        Poly::quad(
            [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]].map(|at| Corner {
                at,
                uv: at,
                shade: at[1],
            }),
        )
    }

    fn area(poly: &Poly) -> f32 {
        let c = poly.corners();
        (0..c.len())
            .map(|i| {
                let (a, b) = (c[i].at, c[(i + 1) % c.len()].at);
                (a[0] * b[1] - b[0] * a[1]) / 2.0
            })
            .sum()
    }

    #[test]
    fn a_cut_halves_it_and_the_attributes_follow() {
        let normal = [0.6, 0.8];
        let one = unit().cut([0.5, 0.5], normal).unwrap();
        let other = unit().cut([0.5, 0.5], normal.map(|n| -n)).unwrap();
        assert!((area(&one) - 0.5).abs() < 1e-6 && (area(&other) - 0.5).abs() < 1e-6);
        for corner in one.corners() {
            assert!((corner.at[0] - corner.uv[0]).abs() < 1e-6);
            assert!((corner.at[1] - corner.shade).abs() < 1e-6);
        }
    }

    #[test]
    fn a_line_beside_it_leaves_all_or_nothing() {
        assert_eq!(
            unit().cut([-1.0, 0.0], [1.0, 0.0]).unwrap().corners().len(),
            4
        );
        assert!(unit().cut([2.0, 0.0], [1.0, 0.0]).is_none());
    }

    #[test]
    fn the_fan_covers_the_polygon() {
        let mut poly = unit();
        for angle in [0.4f32, 1.9, 3.3, 5.0] {
            let normal = [angle.cos(), angle.sin()];
            poly = poly
                .cut([0.5 - 0.5 * normal[0], 0.5 - 0.5 * normal[1]], normal)
                .unwrap();
        }
        let fan: f32 = poly.quads().map(|q| area(&Poly::quad(q))).sum();
        assert!((fan - area(&poly)).abs() < 1e-5);
    }
}
