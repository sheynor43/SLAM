//! The tablet page's screen area by display (ADR-0213): the list of displays SDL gives and
//! how OTD's area on its virtual screen maps to a display's own coordinates. Pure functions:
//! no SDL, no OTD, no I/O.

use slam_otd::Area;

/// One display: its name and its bounds on the virtual screen (x, y, width, height).
#[derive(Clone, Debug, PartialEq)]
pub struct DisplayInfo {
    pub name: String,
    pub bounds: [i32; 4],
}

/// The box holding every display, `None` for no display.
pub fn union_bounds(list: &[DisplayInfo]) -> Option<[i32; 4]> {
    let first = list.first()?.bounds;
    let (mut left, mut top) = (first[0], first[1]);
    let (mut right, mut bottom) = (first[0] + first[2], first[1] + first[3]);
    for d in &list[1..] {
        let [x, y, w, h] = d.bounds;
        left = left.min(x);
        top = top.min(y);
        right = right.max(x + w);
        bottom = bottom.max(y + h);
    }
    Some([left, top, right - left, bottom - top])
}

/// The choice for the area OTD has: the display its centre is in, else (`list.len()`) all
/// displays.
pub fn pick(list: &[DisplayInfo], area: &Area) -> usize {
    list.iter()
        .position(|d| {
            let [x, y, w, h] = d.bounds;
            area.x >= x as f32
                && area.x < (x + w) as f32
                && area.y >= y as f32
                && area.y < (y + h) as f32
        })
        .unwrap_or(list.len())
}

/// The bounds a choice stands for: a display's, or (`list.len()`) the union. `None` without
/// displays.
pub fn bounds_of(list: &[DisplayInfo], choice: usize) -> Option<[i32; 4]> {
    list.get(choice)
        .map(|d| d.bounds)
        .or_else(|| union_bounds(list))
}

/// Whether `area` has the size and centre of `bounds` (within half a pixel); its rotation
/// is not looked at.
pub fn is_whole(area: &Area, bounds: [i32; 4]) -> bool {
    let [x, y, w, h] = bounds;
    let near = |a: f32, b: f32| (a - b).abs() < 0.5;
    near(area.width, w as f32)
        && near(area.height, h as f32)
        && near(area.x, x as f32 + w as f32 / 2.0)
        && near(area.y, y as f32 + h as f32 / 2.0)
}

/// The area covering `bounds`, keeping `rotation`.
pub fn whole(bounds: [i32; 4], rotation: f32) -> Area {
    let [x, y, w, h] = bounds;
    Area {
        width: w as f32,
        height: h as f32,
        x: x as f32 + w as f32 / 2.0,
        y: y as f32 + h as f32 / 2.0,
        rotation,
    }
}

/// Width, height, and the centre relative to the top-left of `bounds`: what the fields show.
pub fn to_local(area: &Area, bounds: [i32; 4]) -> [f32; 4] {
    [
        area.width,
        area.height,
        area.x - bounds[0] as f32,
        area.y - bounds[1] as f32,
    ]
}

/// The area the fields `local` (as [`to_local`]) stand for on the virtual screen.
pub fn from_local(local: [f32; 4], bounds: [i32; 4], rotation: f32) -> Area {
    Area {
        width: local[0],
        height: local[1],
        x: local[2] + bounds[0] as f32,
        y: local[3] + bounds[1] as f32,
        rotation,
    }
}

/// Where the pen is on the tablet's surface (millimetres), given where the system cursor is on
/// the desktop: OTD maps the tablet `area` (turned by its rotation, clockwise) onto the screen
/// area `display` (absolute desktop pixels, centre and size), so this is that map backwards.
/// `None` while the cursor is outside the screen area.
pub fn pen_on_surface(cursor: [f32; 2], display: &Area, tablet: &Area) -> Option<[f32; 2]> {
    if display.width <= 0.0 || display.height <= 0.0 {
        return None;
    }
    let u = (cursor[0] - display.x) / display.width + 0.5;
    let v = (cursor[1] - display.y) / display.height + 0.5;
    if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
        return None;
    }
    let (s, c) = tablet.rotation.to_radians().sin_cos();
    let (lx, ly) = ((u - 0.5) * tablet.width, (v - 0.5) * tablet.height);
    Some([tablet.x + lx * c - ly * s, tablet.y + lx * s + ly * c])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> Vec<DisplayInfo> {
        vec![
            DisplayInfo {
                name: "A".into(),
                bounds: [0, 0, 1920, 1080],
            },
            DisplayInfo {
                name: "B".into(),
                bounds: [1920, -200, 2560, 1440],
            },
        ]
    }

    #[test]
    fn the_union_holds_every_display() {
        assert_eq!(union_bounds(&list()), Some([0, -200, 4480, 1440]));
        assert_eq!(union_bounds(&[]), None);
    }

    #[test]
    fn the_display_with_the_areas_centre_is_picked_else_all() {
        let l = list();
        let at = |x: f32, y: f32| Area {
            x,
            y,
            width: 10.0,
            height: 10.0,
            rotation: 0.0,
        };
        assert_eq!(pick(&l, &at(960.0, 540.0)), 0);
        assert_eq!(pick(&l, &at(3000.0, -100.0)), 1);
        // The edges: the left and top belong to the display, the right and bottom not.
        assert_eq!(pick(&l, &at(1920.0, 0.0)), 1);
        assert_eq!(pick(&l, &at(1919.9, 1080.0)), 2);
        assert_eq!(pick(&l, &at(-5.0, 0.0)), 2);
        assert_eq!(pick(&[], &at(0.0, 0.0)), 0);
    }

    #[test]
    fn a_choice_has_its_bounds_and_all_the_union() {
        let l = list();
        assert_eq!(bounds_of(&l, 1), Some([1920, -200, 2560, 1440]));
        assert_eq!(bounds_of(&l, 2), Some([0, -200, 4480, 1440]));
        assert_eq!(bounds_of(&[], 0), None);
    }

    #[test]
    fn whole_screen_is_the_area_equal_to_the_bounds() {
        let b = [1920, -200, 2560, 1440];
        let a = whole(b, 0.0);
        assert!(is_whole(&a, b));
        assert_eq!((a.x, a.y), (3200.0, 520.0));
        assert!(!is_whole(&Area { width: 2559.0, ..a }, b));
        assert!(!is_whole(&Area { x: a.x + 3.0, ..a }, b));
    }

    #[test]
    fn fields_are_relative_to_the_displays_top_left_and_otd_gets_the_absolute_centre() {
        let b = [1920, -200, 2560, 1440];
        let area = Area {
            width: 800.0,
            height: 600.0,
            x: 2420.0,
            y: 100.0,
            rotation: 0.0,
        };
        let local = to_local(&area, b);
        assert_eq!(local, [800.0, 600.0, 500.0, 300.0]);
        assert_eq!(from_local(local, b, 0.0), area);
        // Editing X by the field moves the absolute centre by the same.
        let moved = from_local([800.0, 600.0, 600.0, 300.0], b, 0.0);
        assert_eq!(moved.x, 2520.0);
    }

    fn pen_areas(rotation: f32) -> (Area, Area) {
        (
            Area {
                width: 1920.0,
                height: 1080.0,
                x: 960.0,
                y: 540.0,
                rotation: 0.0,
            },
            Area {
                width: 100.0,
                height: 50.0,
                x: 60.0,
                y: 40.0,
                rotation,
            },
        )
    }

    fn near(a: Option<[f32; 2]>, b: [f32; 2]) {
        let a = a.expect("inside the screen area");
        assert!(
            (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3,
            "{a:?} {b:?}"
        );
    }

    #[test]
    fn the_pen_is_the_cursor_mapped_back_through_the_area() {
        let (d, t) = pen_areas(0.0);
        near(pen_on_surface([960.0, 540.0], &d, &t), [60.0, 40.0]);
        near(pen_on_surface([0.0, 0.0], &d, &t), [10.0, 15.0]);
        near(pen_on_surface([1920.0, 1080.0], &d, &t), [110.0, 65.0]);
        near(pen_on_surface([1440.0, 270.0], &d, &t), [85.0, 27.5]);
    }

    #[test]
    fn a_turned_area_turns_the_pen_with_it() {
        // 90° clockwise: the right edge of the screen is the bottom of the area.
        let (d, t) = pen_areas(90.0);
        near(pen_on_surface([1920.0, 540.0], &d, &t), [60.0, 90.0]);
        near(pen_on_surface([960.0, 0.0], &d, &t), [85.0, 40.0]);
        let (d, t) = pen_areas(-90.0);
        near(pen_on_surface([1920.0, 540.0], &d, &t), [60.0, -10.0]);
        near(pen_on_surface([960.0, 0.0], &d, &t), [35.0, 40.0]);
    }

    #[test]
    fn outside_the_screen_area_there_is_no_pen() {
        let (d, t) = pen_areas(0.0);
        assert_eq!(pen_on_surface([-0.5, 540.0], &d, &t), None);
        assert_eq!(pen_on_surface([960.0, 1080.5], &d, &t), None);
        assert_eq!(pen_on_surface([5000.0, 5000.0], &d, &t), None);
        // The edges belong to it.
        assert!(pen_on_surface([0.0, 540.0], &d, &t).is_some());
        assert!(pen_on_surface([1920.0, 540.0], &d, &t).is_some());
        let empty = Area { width: 0.0, ..d };
        assert_eq!(pen_on_surface([0.0, 0.0], &empty, &t), None);
    }
}
