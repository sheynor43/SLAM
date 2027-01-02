//! SLAM's own icon set (ADR-0182): original outline drawings on a 24x24 grid (y down),
//! turned into MSDF glyphs like text glyphs so they stay crisp at any size.
//!
//! The style is the mockups': no fills, strokes 2 units wide (2/24 of the em) with round
//! caps and joins. Every path is flattened and stroked into closed contours (a ring is a
//! fill and a hole); strokes may overlap, the glyph generator takes their non-zero union.

use skrifa::outline::OutlinePen;

/// Side of the drawing grid; one em of an icon glyph.
pub const GRID: f32 = 24.0;

type Pt = [f32; 2];

#[derive(Clone, Copy, Debug)]
enum Seg {
    Line(Pt),
    Cubic(Pt, Pt, Pt),
}

impl Seg {
    fn end(self) -> Pt {
        match self {
            Seg::Line(p) | Seg::Cubic(_, _, p) => p,
        }
    }

    fn points(self) -> [Option<Pt>; 3] {
        match self {
            Seg::Line(p) => [Some(p), None, None],
            Seg::Cubic(a, b, p) => [Some(a), Some(b), Some(p)],
        }
    }
}

/// One closed contour.
#[derive(Clone, Debug)]
struct Contour {
    start: Pt,
    segs: Vec<Seg>,
}

fn on_circle(c: Pt, r: f32, deg: f32) -> Pt {
    let a = deg.to_radians();
    [c[0] + r * a.cos(), c[1] + r * a.sin()]
}

impl Contour {
    fn new(start: Pt) -> Self {
        Self {
            start,
            segs: Vec::new(),
        }
    }

    fn end(&self) -> Pt {
        self.segs.last().map_or(self.start, |s| s.end())
    }

    fn line(&mut self, p: Pt) {
        self.segs.push(Seg::Line(p));
    }

    fn cubic(&mut self, a: Pt, b: Pt, p: Pt) {
        self.segs.push(Seg::Cubic(a, b, p));
    }

    /// Appends a circular arc of centre `c` and radius `r` from angle `a0` to `a1` (degrees,
    /// 0 to the right, growing clockwise on screen); the pen must be at the start already.
    fn arc(&mut self, c: Pt, r: f32, a0: f32, a1: f32) {
        let pieces = ((a1 - a0).abs() / 90.0).ceil().max(1.0) as u32;
        let step = (a1 - a0) / pieces as f32;
        for i in 0..pieces {
            let t0 = (a0 + step * i as f32).to_radians();
            let t1 = (a0 + step * (i + 1) as f32).to_radians();
            let k = 4.0 / 3.0 * ((t1 - t0) / 4.0).tan() * r;
            let p0 = [c[0] + r * t0.cos(), c[1] + r * t0.sin()];
            let p3 = [c[0] + r * t1.cos(), c[1] + r * t1.sin()];
            self.cubic(
                [p0[0] - k * t0.sin(), p0[1] + k * t0.cos()],
                [p3[0] + k * t1.sin(), p3[1] - k * t1.cos()],
                p3,
            );
        }
    }

    /// Signed area of the flattened contour (shoelace, y down: positive is clockwise on
    /// screen).
    fn area(&self) -> f32 {
        let mut sum = 0.0;
        let mut prev = self.start;
        let mut add = |p: Pt, prev: &mut Pt| {
            sum += prev[0] * p[1] - p[0] * prev[1];
            *prev = p;
        };
        for seg in &self.segs {
            let from = prev;
            match *seg {
                Seg::Line(p) => add(p, &mut prev),
                Seg::Cubic(a, b, p) => {
                    for i in 1..=8 {
                        let t = i as f32 / 8.0;
                        let u = 1.0 - t;
                        let q = [
                            u * u * u * from[0]
                                + 3.0 * u * u * t * a[0]
                                + 3.0 * u * t * t * b[0]
                                + t * t * t * p[0],
                            u * u * u * from[1]
                                + 3.0 * u * u * t * a[1]
                                + 3.0 * u * t * t * b[1]
                                + t * t * t * p[1],
                        ];
                        add(q, &mut prev);
                    }
                }
            }
        }
        let s = self.start;
        sum += prev[0] * s[1] - s[0] * prev[1];
        sum / 2.0
    }

    fn reversed(&self) -> Contour {
        let mut points = vec![self.start];
        points.extend(self.segs.iter().map(|s| s.end()));
        let mut out = Contour::new(self.end());
        for (i, seg) in self.segs.iter().enumerate().rev() {
            let to = points[i];
            out.segs.push(match *seg {
                Seg::Line(_) => Seg::Line(to),
                Seg::Cubic(a, b, _) => Seg::Cubic(b, a, to),
            });
        }
        out
    }
}

fn rotate_deg(deg: f32) -> (f32, f32) {
    deg.to_radians().sin_cos()
}

fn dist(a: Pt, b: Pt) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn circle(cx: f32, cy: f32, r: f32) -> Contour {
    let mut c = Contour::new([cx + r, cy]);
    c.arc([cx, cy], r, 0.0, 360.0);
    c
}

/// Stroke width of the set, in grid units (2/24 of the em).
const STROKE: f32 = 2.0;
/// Joins turning less than this many degrees are drawn without a round join: they only
/// occur on flattened curves.
const SMOOTH: f32 = 20.0;
/// Largest angle between two points of a flattened circular arc, in degrees.
const ARC_STEP: f32 = 5.0;
/// Pieces of a flattened Bezier curve.
const CURVE_STEPS: usize = 16;

/// The pen's growing outline on one side of a stroke.
#[derive(Default)]
struct Builder {
    contour: Option<Contour>,
}

impl Builder {
    fn point(&mut self, p: Pt) {
        match &mut self.contour {
            None => self.contour = Some(Contour::new(p)),
            Some(c) => {
                if dist(c.end(), p) > 1e-4 {
                    c.line(p);
                }
            }
        }
    }

    fn arc(&mut self, c: Pt, r: f32, a0: f32, a1: f32) {
        self.point(on_circle(c, r, a0));
        if let Some(contour) = &mut self.contour {
            contour.arc(c, r, a0, a1);
        }
    }

    fn finish(self) -> Contour {
        self.contour.expect("a stroke side has points")
    }
}

/// Appends `tail`, which continues from where `out` ends.
fn append(out: &mut Contour, tail: Contour) {
    if dist(out.end(), tail.start) > 1e-4 {
        out.line(tail.start);
    }
    out.segs.extend(tail.segs);
}

/// Angle in degrees of the direction `a` to `b`.
fn heading(a: Pt, b: Pt) -> f32 {
    (b[1] - a[1]).atan2(b[0] - a[0]).to_degrees()
}

/// `deg` wrapped into `(-180, 180]`.
fn wrap(deg: f32) -> f32 {
    let d = deg.rem_euclid(360.0);
    if d > 180.0 { d - 360.0 } else { d }
}

/// Unit normal of a segment heading `deg`: the direction turned a quarter clockwise on
/// screen.
fn normal(deg: f32) -> Pt {
    let (s, c) = rotate_deg(deg);
    [-s, c]
}

/// One side `side` (+1 or -1) of the stroke of the polyline `p`, walked forward.
fn stroke_side(p: &[Pt], closed: bool, side: f32, h: f32) -> Contour {
    let n = p.len();
    let segs = if closed { n } else { n - 1 };
    let theta: Vec<f32> = (0..segs).map(|i| heading(p[i], p[(i + 1) % n])).collect();
    let off = |v: Pt, deg: f32| {
        let nm = normal(deg);
        [v[0] + side * h * nm[0], v[1] + side * h * nm[1]]
    };
    let mut b = Builder::default();
    let joins: Box<dyn Iterator<Item = usize>> = if closed {
        Box::new(0..n)
    } else {
        b.point(off(p[0], theta[0]));
        Box::new(1..n - 1)
    };
    for i in joins {
        let before = theta[(i + segs - 1) % segs];
        let after = theta[i % segs];
        let turn = wrap(after - before);
        let v = p[i];
        if turn.abs() < 0.01 {
            b.point(off(v, after));
        } else if side * turn < 0.0 {
            // Outer side: round join.
            b.point(off(v, before));
            if turn.abs() > SMOOTH {
                let a0 = before + side * 90.0;
                b.arc(v, h, a0, a0 + turn);
            }
            b.point(off(v, after));
        } else {
            // Inner side: where the two offset lines meet.
            let (n0, n1) = (normal(before), normal(after));
            let k = 1.0 + n0[0] * n1[0] + n0[1] * n1[1];
            if k < 0.05 {
                b.point(off(v, before));
                b.point(off(v, after));
            } else {
                b.point([
                    v[0] + side * h * (n0[0] + n1[0]) / k,
                    v[1] + side * h * (n0[1] + n1[1]) / k,
                ]);
            }
        }
    }
    if !closed {
        b.point(off(p[n - 1], theta[segs - 1]));
    }
    b.finish()
}

/// Flattens the SVG path data `d` (`M L H V C Q A Z`, absolute and relative; arcs must be
/// circular) into polylines, each with whether it was closed.
fn svg_path(d: &str) -> Vec<(Vec<Pt>, bool)> {
    struct Scan<'a> {
        b: &'a [u8],
        i: usize,
    }
    impl Scan<'_> {
        fn skip(&mut self) {
            while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b',' | b'\n') {
                self.i += 1;
            }
        }
        fn more(&mut self) -> bool {
            self.skip();
            self.i < self.b.len()
        }
        fn num(&mut self) -> f32 {
            self.skip();
            let from = self.i;
            if matches!(self.b[self.i], b'-' | b'+') {
                self.i += 1;
            }
            while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                self.i += 1;
            }
            if self.i < self.b.len() && self.b[self.i] == b'.' {
                self.i += 1;
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                    self.i += 1;
                }
            }
            std::str::from_utf8(&self.b[from..self.i])
                .ok()
                .and_then(|s| s.parse().ok())
                .expect("a number in the path data")
        }
        fn flag(&mut self) -> bool {
            self.skip();
            self.i += 1;
            self.b[self.i - 1] == b'1'
        }
    }

    let mut s = Scan {
        b: d.as_bytes(),
        i: 0,
    };
    let mut out = Vec::new();
    let (mut cur, mut start): (Pt, Pt) = ([0.0; 2], [0.0; 2]);
    let mut pts: Vec<Pt> = Vec::new();
    let mut cmd = b' ';
    while s.more() {
        if s.b[s.i].is_ascii_alphabetic() {
            cmd = s.b[s.i];
            s.i += 1;
            if cmd == b'z' || cmd == b'Z' {
                out.push((std::mem::take(&mut pts), true));
                cur = start;
            }
            continue;
        }
        let rel = cmd.is_ascii_lowercase();
        let base = if rel { cur } else { [0.0; 2] };
        if cmd.eq_ignore_ascii_case(&b'm') {
            if !pts.is_empty() {
                out.push((std::mem::take(&mut pts), false));
            }
            let (x, y) = (s.num(), s.num());
            cur = [base[0] + x, base[1] + y];
            start = cur;
            pts.push(cur);
            cmd = if rel { b'l' } else { b'L' };
            continue;
        }
        if pts.is_empty() {
            pts.push(cur);
            start = cur;
        }
        match cmd.to_ascii_lowercase() {
            b'l' => {
                let (x, y) = (s.num(), s.num());
                cur = [base[0] + x, base[1] + y];
                pts.push(cur);
            }
            b'h' => {
                let x = s.num();
                cur = [base[0] + x, cur[1]];
                pts.push(cur);
            }
            b'v' => {
                let y = s.num();
                cur = [cur[0], base[1] + y];
                pts.push(cur);
            }
            b'c' => {
                let mut q = [[0.0f32; 2]; 3];
                for p in &mut q {
                    *p = [base[0] + s.num(), base[1] + s.num()];
                }
                let p0 = cur;
                for k in 1..=CURVE_STEPS {
                    let t = k as f32 / CURVE_STEPS as f32;
                    let u = 1.0 - t;
                    let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
                    pts.push([
                        w[0] * p0[0] + w[1] * q[0][0] + w[2] * q[1][0] + w[3] * q[2][0],
                        w[0] * p0[1] + w[1] * q[0][1] + w[2] * q[1][1] + w[3] * q[2][1],
                    ]);
                }
                cur = q[2];
            }
            b'q' => {
                let mut q = [[0.0f32; 2]; 2];
                for p in &mut q {
                    *p = [base[0] + s.num(), base[1] + s.num()];
                }
                let p0 = cur;
                for k in 1..=CURVE_STEPS {
                    let t = k as f32 / CURVE_STEPS as f32;
                    let u = 1.0 - t;
                    pts.push([
                        u * u * p0[0] + 2.0 * u * t * q[0][0] + t * t * q[1][0],
                        u * u * p0[1] + 2.0 * u * t * q[0][1] + t * t * q[1][1],
                    ]);
                }
                cur = q[1];
            }
            b'a' => {
                let (r, _ry, _rot) = (s.num(), s.num(), s.num());
                let (large, sweep) = (s.flag(), s.flag());
                let (x, y) = (s.num(), s.num());
                let to = [base[0] + x, base[1] + y];
                svg_arc(&mut pts, cur, to, r, large, sweep);
                cur = to;
            }
            other => panic!("unsupported path command {}", other as char),
        }
    }
    if !pts.is_empty() {
        out.push((pts, false));
    }
    out
}

/// Appends the circular arc of radius `r` from `from` to `to` (the SVG arc rules) to
/// `pts`, without `from`.
fn svg_arc(pts: &mut Vec<Pt>, from: Pt, to: Pt, r: f32, large: bool, sweep: bool) {
    let (hx, hy) = ((from[0] - to[0]) / 2.0, (from[1] - to[1]) / 2.0);
    let lambda = (hx * hx + hy * hy) / (r * r);
    let r = if lambda > 1.0 { r * lambda.sqrt() } else { r };
    let num = r * r * r * r - r * r * hy * hy - r * r * hx * hx;
    let den = r * r * hy * hy + r * r * hx * hx;
    let mut coef = (num / den.max(1e-9)).max(0.0).sqrt();
    if large == sweep {
        coef = -coef;
    }
    let (cx, cy) = (
        coef * hy + (from[0] + to[0]) / 2.0,
        -coef * hx + (from[1] + to[1]) / 2.0,
    );
    let a0 = ((hy - (cy - (from[1] + to[1]) / 2.0)) / r)
        .atan2((hx - (cx - (from[0] + to[0]) / 2.0)) / r);
    let a1 = ((-hy - (cy - (from[1] + to[1]) / 2.0)) / r)
        .atan2((-hx - (cx - (from[0] + to[0]) / 2.0)) / r);
    let mut delta = a1 - a0;
    if !sweep && delta > 0.0 {
        delta -= std::f32::consts::TAU;
    } else if sweep && delta < 0.0 {
        delta += std::f32::consts::TAU;
    }
    let steps = (delta.to_degrees().abs() / ARC_STEP).ceil().max(1.0) as usize;
    for k in 1..=steps {
        let a = a0 + delta * k as f32 / steps as f32;
        pts.push([cx + r * a.cos(), cy + r * a.sin()]);
    }
    // Land exactly on the end point.
    if let Some(last) = pts.last_mut() {
        *last = to;
    }
}

/// The icon being drawn.
#[derive(Default)]
struct Canvas {
    contours: Vec<Contour>,
}

impl Canvas {
    /// Adds a filled contour, wound the way solid shapes are.
    fn fill(&mut self, c: Contour) {
        self.contours
            .push(if c.area() > 0.0 { c.reversed() } else { c });
    }

    /// Adds a hole, which must lie inside one fill.
    fn hole(&mut self, c: Contour) {
        self.contours
            .push(if c.area() > 0.0 { c } else { c.reversed() });
    }

    /// A solid disc.
    fn dot(&mut self, cx: f32, cy: f32, r: f32) {
        self.fill(circle(cx, cy, r));
    }

    /// A stroked circle of mid radius `r`.
    fn ring(&mut self, cx: f32, cy: f32, r: f32) {
        let h = STROKE / 2.0;
        self.fill(circle(cx, cy, r + h));
        if r > h + 0.01 {
            self.hole(circle(cx, cy, r - h));
        }
    }

    /// A stroked rounded rectangle.
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        let d = format!(
            "M{} {}h{}a{r} {r} 0 0 1 {r} {r}v{}a{r} {r} 0 0 1-{r} {r}h-{}a{r} {r} 0 0 1-{r}-{r}v-{}a{r} {r} 0 0 1 {r}-{r}z",
            x + r,
            y,
            w - 2.0 * r,
            h - 2.0 * r,
            w - 2.0 * r,
            h - 2.0 * r,
        );
        self.path(&d);
    }

    /// Strokes every subpath of the SVG path data `d`.
    fn path(&mut self, d: &str) {
        for (pts, closed) in svg_path(d) {
            self.stroke(&pts, closed);
        }
    }

    /// Strokes the polyline `pts` with round caps and joins.
    fn stroke(&mut self, pts: &[Pt], closed: bool) {
        let h = STROKE / 2.0;
        let mut p: Vec<Pt> = Vec::with_capacity(pts.len());
        for &q in pts {
            if p.last().is_none_or(|&l| dist(l, q) > 1e-4) {
                p.push(q);
            }
        }
        if closed && p.len() > 1 && dist(p[0], p[p.len() - 1]) <= 1e-4 {
            p.pop();
        }
        if p.len() == 1 {
            self.dot(p[0][0], p[0][1], h);
            return;
        }
        let closed = closed && p.len() > 2;
        let n = p.len();
        let left = stroke_side(&p, closed, 1.0, h);
        let right = stroke_side(&p, closed, -1.0, h);
        if closed {
            let (outer, inner) = if left.area().abs() >= right.area().abs() {
                (left, right)
            } else {
                (right, left)
            };
            self.fill(outer);
            self.hole(inner);
            return;
        }
        let (first, last) = (heading(p[0], p[1]), heading(p[n - 2], p[n - 1]));
        let mut out = left;
        let end = p[n - 1];
        append_arc(&mut out, end, h, last + 90.0, last - 90.0);
        append(&mut out, right.reversed());
        append_arc(&mut out, p[0], h, first - 90.0, first - 270.0);
        self.fill(out);
    }
}

fn append_arc(out: &mut Contour, c: Pt, r: f32, a0: f32, a1: f32) {
    let from = on_circle(c, r, a0);
    if dist(out.end(), from) > 1e-4 {
        out.line(from);
    }
    out.arc(c, r, a0, a1);
}

/// Icons of the set. The order is the glyph id of [`crate::GlyphKey::icon`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum Icon {
    /// Speaker with sound waves.
    Audio,
    /// Clock.
    Offset,
    /// Keyboard.
    Keys,
    /// Monitor.
    Layout,
    /// Brush.
    Skin,
    /// Lightning bolt.
    Frame,
    /// Gamepad.
    Gameplay,
    /// Folder.
    Library,
    /// Tablet with a pen.
    Tablet,
    /// Speech bubble.
    Feedback,
    /// Cog.
    Gear,
    /// House.
    Home,
    /// Music note.
    Note,
    /// Play triangle.
    Play,
    /// Two bars.
    Pause,
    /// Bar and a triangle pointing left.
    Prev,
    /// Triangle pointing right and a bar.
    Next,
    /// Push pin.
    Pin,
    /// Plus.
    Plus,
    /// Counter-clockwise arrow.
    Reset,
    /// Sparkles.
    Mods,
    /// Die.
    Random,
    /// Power symbol: a ring open at the top and a bar through the gap.
    Power,
    /// Magnifying glass.
    Search,
    /// Bug.
    Bug,
    /// Document with a folded corner and text lines.
    File,
    /// Arrow leaving a box.
    External,
    /// Branching line between three nodes.
    Branch,
    /// Chevron pointing down.
    Chevron,
    /// Chevron pointing up.
    ChevronUp,
    /// Pencil, slanted.
    Pen,
    /// Arrow leaving an open tray.
    Export,
    /// Bin with a lid.
    Trash,
    /// Check mark.
    Check,
    /// Two arrows in opposite directions.
    Swap,
    /// Floppy disk.
    Save,
    /// Four corner brackets: fill the whole area.
    Maximize,
    /// Crosshair: centre.
    Centre,
    /// Triangle with an exclamation mark.
    Warning,
    /// Arrow into a tray.
    Download,
    /// Chevron pointing left (the back button).
    ChevronLeft,
    /// Notification bell.
    Bell,
    /// Sun with radial marks.
    Sun,
    /// Crescent moon.
    Moon,
    /// Split circle for contrast.
    Contrast,
    /// Three tracks with adjustable knobs.
    Sliders,
    /// Sound wave.
    Wave,
    /// Headphones.
    Headphones,
    /// Mouse pointer.
    Cursor,
    /// Three stacked layers.
    Layers,
    /// Link between two items.
    Link,
    /// Monitor.
    Monitor,
    /// Two crossing arrows.
    Shuffle,
    /// Two arrows chasing each other.
    Repeat,
    /// The same with a "1" inside.
    RepeatOne,
    /// Bulleted list.
    Queue,
    /// List lines with a note.
    Playlist,
    /// Six dots to drag by.
    Handle,
    /// Speaker with a cross, for muted audio output.
    AudioMuted,
    /// Two overlapping sheets (duplicate).
    Copy,
    /// Closed padlock.
    Lock,
    /// Eye.
    Eye,
    /// Eye struck through: hidden.
    EyeOff,
    /// Chevron pointing right (a submenu).
    ChevronRight,
    /// A globe: a web site.
    Globe,
    /// GitHub's cat: the sources.
    Github,
    /// Head and shoulders.
    User,
    /// A capital T: a title.
    Title,
    /// Five-pointed star, outlined.
    Star,
    /// A heart: support for the project.
    Heart,
    /// A ring with a dot in the middle: a circle to hit (the stable panel's gameplay).
    Ring,
    /// A spanner: upkeep (the stable panel's maintenance).
    Wrench,
}

impl Icon {
    /// Every icon, by glyph id.
    pub const ALL: [Icon; 72] = [
        Icon::Audio,
        Icon::Offset,
        Icon::Keys,
        Icon::Layout,
        Icon::Skin,
        Icon::Frame,
        Icon::Gameplay,
        Icon::Library,
        Icon::Tablet,
        Icon::Feedback,
        Icon::Gear,
        Icon::Home,
        Icon::Note,
        Icon::Play,
        Icon::Pause,
        Icon::Prev,
        Icon::Next,
        Icon::Pin,
        Icon::Plus,
        Icon::Reset,
        Icon::Mods,
        Icon::Random,
        Icon::Power,
        Icon::Search,
        Icon::Bug,
        Icon::File,
        Icon::External,
        Icon::Branch,
        Icon::Chevron,
        Icon::ChevronUp,
        Icon::Pen,
        Icon::Export,
        Icon::Trash,
        Icon::Check,
        Icon::Swap,
        Icon::Save,
        Icon::Maximize,
        Icon::Centre,
        Icon::Warning,
        Icon::Download,
        Icon::ChevronLeft,
        Icon::Bell,
        Icon::Sun,
        Icon::Moon,
        Icon::Contrast,
        Icon::Sliders,
        Icon::Wave,
        Icon::Headphones,
        Icon::Cursor,
        Icon::Layers,
        Icon::Link,
        Icon::Monitor,
        Icon::Shuffle,
        Icon::Repeat,
        Icon::RepeatOne,
        Icon::Queue,
        Icon::Playlist,
        Icon::Handle,
        Icon::AudioMuted,
        Icon::Copy,
        Icon::Lock,
        Icon::Eye,
        Icon::EyeOff,
        Icon::ChevronRight,
        Icon::Globe,
        Icon::Github,
        Icon::User,
        Icon::Title,
        Icon::Star,
        Icon::Heart,
        Icon::Ring,
        Icon::Wrench,
    ];

    /// The glyph id of this icon.
    pub fn id(self) -> u16 {
        self as u16
    }

    /// The icon with glyph id `id`.
    pub fn from_id(id: u16) -> Option<Icon> {
        Self::ALL.get(usize::from(id)).copied()
    }

    fn canvas(self) -> Canvas {
        let mut c = Canvas::default();
        match self {
            Icon::Audio => audio(&mut c),
            Icon::Offset => clock(&mut c),
            Icon::Keys => keyboard(&mut c),
            Icon::Layout => monitor(&mut c),
            Icon::Skin => brush(&mut c),
            Icon::Frame => bolt(&mut c),
            Icon::Gameplay => gamepad(&mut c),
            Icon::Library => folder(&mut c),
            Icon::Tablet => tablet(&mut c),
            Icon::Feedback => speech(&mut c),
            Icon::Gear => gear(&mut c),
            Icon::Home => home(&mut c),
            Icon::Note => note(&mut c),
            Icon::Play => play(&mut c),
            Icon::Pause => pause(&mut c),
            Icon::Prev => skip(&mut c, false),
            Icon::Next => skip(&mut c, true),
            Icon::Pin => pin(&mut c),
            Icon::Plus => plus(&mut c),
            Icon::Reset => reset(&mut c),
            Icon::Mods => sparkles(&mut c),
            Icon::Random => die(&mut c),
            Icon::Power => power(&mut c),
            Icon::Search => search(&mut c),
            Icon::Bug => bug(&mut c),
            Icon::File => file(&mut c),
            Icon::External => external(&mut c),
            Icon::Branch => branch(&mut c),
            Icon::Chevron => chevron(&mut c, false),
            Icon::ChevronUp => chevron(&mut c, true),
            Icon::Pen => pencil(&mut c),
            Icon::Export => export(&mut c),
            Icon::Trash => trash(&mut c),
            Icon::Check => check(&mut c),
            Icon::ChevronLeft => c.path("M15 5l-7 7 7 7"),
            Icon::User => {
                c.ring(12.0, 8.0, 4.0);
                c.path("M4.5 20.5C5.5 16.5 8.5 15 12 15C15.5 15 18.5 16.5 19.5 20.5");
            }
            Icon::Title => c.path("M5 6h14M12 6v13"),
            Icon::Star => c.path(
                "M12 3.5L14.6 9L20.6 9.8L16.2 14L17.3 20L12 17L6.7 20L7.8 14L3.4 9.8L9.4 9z",
            ),
            Icon::Swap => c.path("M7 7h12l-3-3M17 17H5l3 3"),
            Icon::Save => {
                c.path("M5 4h11l3 3v13H5z");
                c.path("M8 4v5h7V4M8 20v-6h8v6");
            }
            Icon::Maximize => c.path("M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5"),
            Icon::Centre => {
                c.ring(12.0, 12.0, 3.0);
                c.path("M12 2v4M12 18v4M2 12h4M18 12h4");
            }
            Icon::Warning => {
                c.path("M12 4l9 16H3z");
                c.path("M12 10v4M12 17v.5");
            }
            Icon::Download => {
                c.path("M12 4v10.95");
                c.path("M7.5 10.5L12 15l4.5-4.5");
                c.path("M5 20h14");
            }
            Icon::Bell => {
                c.path("M12 3c-3.1 0-5.5 2.4-5.5 5.5 0 4-1 6-2.5 8.5h16c-1.5-2.5-2.5-4.5-2.5-8.5C17.5 5.4 15.1 3 12 3z");
                c.path("M10 20c1 1.3 3 1.3 4 0");
            }
            Icon::Sun => {
                c.ring(12.0, 12.0, 4.0);
                c.path("M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.5 1.5m11 11L19 19M5 19l1.5-1.5m11-11L19 5");
            }
            Icon::Moon => c.path("M20.5 14.2A8.5 8.5 0 0 1 9.8 3.5a8.6 8.6 0 1 0 10.7 10.7Z"),
            Icon::Contrast => {
                c.ring(12.0, 12.0, 8.0);
                c.path("M12 4v16m0-14 3 3m-3 1 5 5m-5-1 3 3");
            }
            Icon::Sliders => c.path("M4 6h7m4 0h5M4 12h3m4 0h9M4 18h10m4 0h2M11 4v4m-4 2v4m7 2v4"),
            Icon::Wave => c.path("M3 12h3l3-7 4 14 3-7h5"),
            Icon::Headphones => c.path("M4 14v-2a8 8 0 0 1 16 0v2M4 14h4v6H6a2 2 0 0 1-2-2v-4Zm16 0h-4v6h2a2 2 0 0 0 2-2v-4Z"),
            Icon::Cursor => c.path("m4 3 15 10-7 1-3 7L4 3Z"),
            Icon::Layers => c.path("m12 4 9 5-9 5-9-5 9-5Zm-8 9 8 4 8-4M4 17l8 4 8-4"),
            Icon::Link => c.path("m9 15 6-6m-9 7-1 1a3 3 0 0 0 4 4l4-4m-2-10 4-4a3 3 0 0 1 4 4l-1 1"),
            Icon::Monitor => monitor(&mut c),
            Icon::Shuffle => {
                c.path("M3 7h3.5c4 0 5 10 11 10H20M3 17h3.5c4 0 5-10 11-10H20");
                c.path("M18.5 14.5L21 17l-2.5 2.5M18.5 4.5L21 7l-2.5 2.5");
            }
            Icon::Repeat => repeat(&mut c),
            Icon::RepeatOne => {
                repeat(&mut c);
                c.path("M11 10.5l1.5-1V14.5");
            }
            Icon::Queue => c.path("M8 6h12M8 12h12M8 18h12M4 6h.01M4 12h.01M4 18h.01"),
            Icon::Playlist => {
                c.path("M3 6h12M3 11h12M3 16h6M19 6v11");
                c.ring(16.5, 17.0, 2.5);
            }
            Icon::Globe => {
                c.path("M3 12a9 9 0 1 0 18 0a9 9 0 1 0-18 0z");
                c.path(
                    "M3 12h18M12 3c3 3 3.5 6 3.5 9c0 3-.5 6-3.5 9c-3-3-3.5-6-3.5-9c0-3 .5-6 3.5-9z",
                );
            }
            Icon::Github => {
                c.path("M9 19c-4.5 1.5-4.5-2.2-6-2.7");
                c.path(concat!(
                    "M15 21v-3.4c0-1 .1-1.4-.5-2 2.8-.3 5.5-1.4 5.5-6a4.7 4.7 0 0 0-1.3-3.2",
                    "a4.3 4.3 0 0 0-.1-3.2c0 0-1.1-.3-3.5 1.3a12 12 0 0 0-6.2 0",
                    "C6.5 2.9 5.4 3.2 5.4 3.2a4.3 4.3 0 0 0-.1 3.2A4.7 4.7 0 0 0 4 9.6",
                    "c0 4.6 2.7 5.7 5.5 6c-.6.6-.6 1.2-.5 2V21"
                ));
            }
            Icon::Handle => c.path("M9 6h.01M15 6h.01M9 12h.01M15 12h.01M9 18h.01M15 18h.01"),
            Icon::AudioMuted => {
                c.path("M4 9v6h4l5 4V5L8 9z");
                c.path("M16.5 9.5l5 5M21.5 9.5l-5 5");
            }
            Icon::Copy => {
                c.path("M10 8h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-8a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2Z");
                c.path("M4 16V4h12");
            }
            Icon::Lock => {
                c.path("M7 11h10a2 2 0 0 1 2 2v5a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2v-5a2 2 0 0 1 2-2Z");
                c.path("M8 11V8a4 4 0 0 1 8 0v3");
            }
            Icon::Eye | Icon::EyeOff => {
                c.path("M2.5 12Q6 5.5 12 5.5Q18 5.5 21.5 12Q18 18.5 12 18.5Q6 18.5 2.5 12Z");
                c.path("M9 12a3 3 0 1 0 6 0a3 3 0 1 0 -6 0Z");
                if self == Icon::EyeOff {
                    c.path("M4 20L20 4");
                }
            }
            Icon::ChevronRight => c.path("M9 6l6 6-6 6"),
            Icon::Heart => c.path(concat!(
                "M12 20.5C8.5 17.7 3 13.6 3 8.9C3 6.1 5.1 4 7.7 4C9.5 4 11.1 5 12 6.6",
                "C12.9 5 14.5 4 16.3 4C18.9 4 21 6.1 21 8.9C21 13.6 15.5 17.7 12 20.5Z"
            )),
            Icon::Ring => {
                c.ring(12.0, 12.0, 8.0);
                c.dot(12.0, 12.0, 2.5);
            }
            Icon::Wrench => wrench(&mut c),
        }
        c
    }

    /// Feeds the outline to `pen` in font convention: y up, the baseline at the bottom of
    /// the grid, points on a 1/1024 grid so shared corners coincide exactly.
    pub fn draw(self, pen: &mut impl OutlinePen) {
        let q = |p: Pt| {
            [
                (p[0] * 1024.0).round() / 1024.0,
                ((GRID - p[1]) * 1024.0).round() / 1024.0,
            ]
        };
        for c in self.canvas().contours {
            let s = q(c.start);
            pen.move_to(s[0], s[1]);
            for seg in &c.segs {
                match *seg {
                    Seg::Line(p) => {
                        let p = q(p);
                        pen.line_to(p[0], p[1]);
                    }
                    Seg::Cubic(a, b, p) => {
                        let (a, b, p) = (q(a), q(b), q(p));
                        pen.curve_to(a[0], a[1], b[0], b[1], p[0], p[1]);
                    }
                }
            }
            pen.close();
        }
    }

    /// Bounds of every control point of the outline on the grid (y down):
    /// `[min_x, min_y, max_x, max_y]`.
    pub fn bounds(self) -> [f32; 4] {
        let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        let mut grow = |p: Pt| {
            b = [
                b[0].min(p[0]),
                b[1].min(p[1]),
                b[2].max(p[0]),
                b[3].max(p[1]),
            ];
        };
        for c in self.canvas().contours {
            grow(c.start);
            for seg in &c.segs {
                for p in seg.points().into_iter().flatten() {
                    grow(p);
                }
            }
        }
        b
    }
}

// The drawings below follow the outline icon set of the design mockups
// (docs/design/mockups/icons.html), path for path; the ones the mockups do not have are
// drawn the same way: 2 units of stroke, round caps and joins, no fills.

fn audio(c: &mut Canvas) {
    c.path("M4 9v6h4l5 4V5L8 9z");
    c.path("M16 9a4 4 0 0 1 0 6M18.5 6.5a8 8 0 0 1 0 11");
}

fn clock(c: &mut Canvas) {
    c.ring(12.0, 12.0, 9.0);
    c.path("M12 7v5l3 2");
}

fn keyboard(c: &mut Canvas) {
    c.rect(2.5, 6.0, 19.0, 12.0, 2.0);
    c.path("M6 10h1M10 10h1M14 10h1M18 10h0M7 14h10");
}

fn monitor(c: &mut Canvas) {
    c.rect(3.0, 4.0, 18.0, 12.0, 2.0);
    c.path("M8 20h8M12 16v4");
}

fn brush(c: &mut Canvas) {
    c.path("M14.5 4.5l5 5-8.5 8.5-5-5z");
    c.path("M6 13c-2.5 1-1.5 4.5-4 6 3 1.5 7.5 1 9-1");
}

fn bolt(c: &mut Canvas) {
    c.path("M13 2.5L4.5 13.5H11l-1 8 8.5-11H12z");
}

fn gamepad(c: &mut Canvas) {
    c.path("M7 6h10a5 5 0 0 1 4.9 4.2l.8 4.6a2.6 2.6 0 0 1-4.5 2.1L16 14.5H8l-2.2 2.4a2.6 2.6 0 0 1-4.5-2.1l.8-4.6A5 5 0 0 1 7 6z");
    c.path("M8 8.8v3M6.5 10.3h3");
    c.dot(15.3, 9.3, 1.15);
    c.dot(17.7, 11.3, 1.15);
}

fn folder(c: &mut Canvas) {
    c.path("M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z");
}

fn speech(c: &mut Canvas) {
    c.path("M4 5h16a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1h-8l-5 4v-4H4a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1z");
    c.path("M8 9.5h8M8 12.7h5");
}

fn tablet(c: &mut Canvas) {
    c.rect(3.0, 5.0, 18.0, 14.0, 2.0);
    c.path("M14 15l4-6");
}

fn gear(c: &mut Canvas) {
    c.ring(12.0, 12.0, 3.2);
    c.path(
        "M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z",
    );
}

fn home(c: &mut Canvas) {
    c.path("M3 11l9-7 9 7v9a1 1 0 0 1-1 1h-5v-6H9v6H4a1 1 0 0 1-1-1z");
}

fn note(c: &mut Canvas) {
    c.path("M9 18V5l11-2v13");
    c.ring(6.0, 18.0, 3.0);
    c.ring(17.0, 16.0, 3.0);
}

fn play(c: &mut Canvas) {
    c.path("M7 4.5L19 12 7 19.5z");
}

fn pause(c: &mut Canvas) {
    c.rect(6.0, 4.0, 4.0, 16.0, 1.0);
    c.rect(14.0, 4.0, 4.0, 16.0, 1.0);
}

fn skip(c: &mut Canvas, next: bool) {
    if next {
        c.path("M5 4.5L15 12 5 19.5zM19 5v14");
    } else {
        c.path("M19 4.5L9 12l10 7.5zM5 5v14");
    }
}

fn repeat(c: &mut Canvas) {
    c.path("M4 11V9a3 3 0 0 1 3-3h12.5M17 3l3 3-3 3");
    c.path("M20 13v2a3 3 0 0 1-3 3H4.5M7 21l-3-3 3-3");
}

fn pin(c: &mut Canvas) {
    c.path("M9 3h6l-.8 7L17 13v2H7v-2l2.8-3z");
    c.path("M12 15v6");
}

fn plus(c: &mut Canvas) {
    c.path("M12 5v14M5 12h14");
}

fn reset(c: &mut Canvas) {
    c.path("M3 12a9 9 0 1 0 3-6.7L3 8.06");
    c.path("M3 3v5h5");
}

fn sparkles(c: &mut Canvas) {
    c.path("M10 5Q10.8 11.2 17 13 10.8 14.8 10 21 9.2 14.8 3 13 9.2 11.2 10 5z");
    c.path("M19 3v4M17 5h4");
}

fn power(c: &mut Canvas) {
    c.path("M17.66 7.34A8 8 0 1 1 6.34 7.34");
    c.path("M12 2.5v9");
}

fn search(c: &mut Canvas) {
    c.ring(11.0, 11.0, 7.0);
    c.path("M20 20l-4-4");
}

fn bug(c: &mut Canvas) {
    c.rect(7.0, 8.0, 10.0, 13.0, 5.0);
    c.path("M9.2 8a2.8 2.8 0 0 1 5.6 0M10 5.6L8.5 3M14 5.6L15.5 3");
    c.path("M12 21v-9M7 12.5H3M7 16.5H3M7.6 10.5L4.5 8.5M16.4 10.5l3.1-2M17 12.5h4M17 16.5h4M8 19.5l-3 2M16 19.5l3 2");
}

fn file(c: &mut Canvas) {
    c.path("M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z");
    c.path("M14.05 3.05v4.95h4.9M9 13h6M9 17h6");
}

fn external(c: &mut Canvas) {
    c.path(
        "M14 4h6v6M19.95 4.05l-8.95 8.95M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5",
    );
}

fn branch(c: &mut Canvas) {
    c.ring(6.0, 5.0, 2.0);
    c.ring(6.0, 19.0, 2.0);
    c.ring(18.0, 7.0, 2.0);
    c.path("M6 7v10M18 9a6 6 0 0 1-6 6H6");
}

fn chevron(c: &mut Canvas, up: bool) {
    c.path(if up { "M6 15l6-6 6 6" } else { "M6 9l6 6 6-6" });
}

fn pencil(c: &mut Canvas) {
    c.path("M4 20h4L19 9l-4-4L4 16z");
    c.path("M13.5 6.5l4 4");
}

fn export(c: &mut Canvas) {
    c.path("M12 15V4.05");
    c.path("M7.5 8.5L12 4l4.5 4.5");
    c.path("M5 14v5h14v-5");
}

fn trash(c: &mut Canvas) {
    c.path("M4 7h16");
    c.path("M9 7V4.5h6V7");
    c.path("M6.5 7l1 13h9l1-13");
}

fn check(c: &mut Canvas) {
    c.path("M5 12.5l4.5 4.5L19 7.5");
}

/// A spanner lying from the bottom left to the top right: an open head at the top right,
/// its gap turned outwards, a straight shaft and a ring at the handle's end.
fn wrench(c: &mut Canvas) {
    c.path("M20.4 7.2A4.5 4.5 0 1 1 16.8 3.6");
    c.path("M12.8 11.2L6.6 17.4");
    c.ring(5.2, 18.8, 2.0);
}

fn die(c: &mut Canvas) {
    c.rect(3.0, 3.0, 18.0, 18.0, 4.0);
    for (x, y) in [
        (8.5, 8.5),
        (15.5, 8.5),
        (12.0, 12.0),
        (8.5, 15.5),
        (15.5, 15.5),
    ] {
        c.dot(x, y, 1.3);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::msdf::generate_icon;
    use crate::{DISTANCE_RANGE, GlyphKey, PADDING};

    #[test]
    fn every_icon_has_contours_inside_the_grid() {
        for icon in Icon::ALL {
            assert_eq!(Icon::from_id(icon.id()), Some(icon));
            let canvas = icon.canvas();
            assert!(!canvas.contours.is_empty(), "{icon:?}");
            assert!(canvas.contours.iter().all(|c| !c.segs.is_empty()));
            let [x0, y0, x1, y1] = icon.bounds();
            assert!(
                x0 >= -0.05 && y0 >= -0.05 && x1 <= GRID + 0.05 && y1 <= GRID + 0.05,
                "{icon:?} {:?}",
                icon.bounds()
            );
            // Big enough to read, and centred within a grid unit and a half.
            assert!(
                (x1 - x0).max(y1 - y0) > 12.0 && (x1 - x0).min(y1 - y0) > 7.0,
                "{icon:?} too small"
            );
            let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
            assert!(
                (cx - 12.0).abs() < 1.6 && (cy - 12.0).abs() < 1.6,
                "{icon:?} off centre {cx} {cy}"
            );
        }
    }

    #[test]
    fn every_icon_makes_a_bitmap() {
        for hires in [false, true] {
            for icon in Icon::ALL {
                let key = GlyphKey::icon(icon, hires);
                assert_eq!(key.as_icon(), Some(icon));
                let bitmap = generate_icon(key).unwrap().unwrap();
                let side = key.em_px() as u32 + 2 * PADDING;
                assert!(bitmap.image.size.width <= side && bitmap.image.size.height <= side);
                assert!(bitmap.image.size.width > 8 && bitmap.image.size.height > 8);
            }
        }
    }

    /// Whether the field at grid point `(x, y)` (y down) is inside the shape.
    fn inside(icon: Icon, x: f32, y: f32) -> bool {
        let key = GlyphKey::icon(icon, false);
        let bitmap = generate_icon(key).unwrap().unwrap();
        let s = key.em_px() / GRID;
        let px = (x * s - bitmap.offset[0]).floor() as usize;
        let py = ((y - GRID) * s - bitmap.offset[1]).floor() as usize;
        let w = bitmap.image.size.width as usize;
        let i = (py * w + px) * 4;
        let p = &bitmap.image.pixels;
        let (r, g, b) = (p[i], p[i + 1], p[i + 2]);
        r.max(g).min(r.min(g).max(b)) > 127
    }

    #[test]
    fn strokes_are_filled_and_the_spaces_between_are_empty() {
        // Die: the frame and the centre pip are filled, the space around the pip is not.
        assert!(inside(Icon::Random, 3.0, 12.0));
        assert!(inside(Icon::Random, 12.0, 12.0));
        assert!(!inside(Icon::Random, 6.0, 12.0));
        assert!(!inside(Icon::Random, 0.5, 12.0));
        // Gamepad: the shell's edge and the cross are filled, the shell between is not.
        assert!(inside(Icon::Gameplay, 12.0, 6.0));
        assert!(inside(Icon::Gameplay, 8.0, 10.3));
        assert!(!inside(Icon::Gameplay, 12.0, 10.3));
        // Clock: the rim and a hand, the face is empty.
        assert!(inside(Icon::Offset, 3.0, 12.0));
        assert!(inside(Icon::Offset, 12.0, 9.0));
        assert!(!inside(Icon::Offset, 8.0, 12.0));
        // Document: the edge and a text line are filled, the page and the outside are not.
        assert!(inside(Icon::File, 5.0, 12.0));
        assert!(inside(Icon::File, 12.0, 13.0));
        assert!(!inside(Icon::File, 12.0, 10.0));
        assert!(!inside(Icon::File, 2.0, 12.0));
        // Bug: the body edge and the centre line are filled, the body between is not.
        assert!(inside(Icon::Bug, 7.0, 14.0));
        assert!(inside(Icon::Bug, 12.0, 16.0));
        assert!(!inside(Icon::Bug, 9.5, 14.0));
        // External: the box edge and the arrow run, the box inside is empty.
        assert!(inside(Icon::External, 4.0, 12.0));
        assert!(inside(Icon::External, 15.5, 8.5));
        assert!(!inside(Icon::External, 8.0, 12.0));
        // Branch: nodes are rings joined by lines.
        assert!(inside(Icon::Branch, 6.0, 3.0));
        assert!(!inside(Icon::Branch, 6.0, 5.0));
        assert!(inside(Icon::Branch, 6.0, 12.0));
        // Chevron: the tip is filled, the space above it is not.
        assert!(inside(Icon::Chevron, 12.0, 15.0));
        assert!(!inside(Icon::Chevron, 12.0, 10.0));
        assert!(inside(Icon::ChevronUp, 12.0, 9.0));
        assert!(!inside(Icon::ChevronUp, 12.0, 14.0));
        // Ring: the rim and the dot in the middle, the space between is empty.
        assert!(inside(Icon::Ring, 4.0, 12.0));
        assert!(inside(Icon::Ring, 12.0, 12.0));
        assert!(!inside(Icon::Ring, 7.5, 12.0));
        // Wrench: the head's rim and the shaft, the head's gap and the middle are empty.
        assert!(inside(Icon::Wrench, 11.5, 8.0));
        assert!(inside(Icon::Wrench, 9.7, 14.3));
        assert!(!inside(Icon::Wrench, 16.0, 8.0));
        assert!(!inside(Icon::Wrench, 20.0, 4.0));
    }

    #[test]
    fn strokes_are_two_units_wide() {
        // The check mark's long arm runs from (9.5, 17) to (19, 7.5): a stroke 2 wide.
        assert!(inside(Icon::Check, 14.0, 12.2));
        assert!(!inside(Icon::Check, 14.0, 9.8));
        assert!(!inside(Icon::Check, 14.0, 14.6));
        // A vertical line at x = 12: filled to 1 unit either side.
        assert!(inside(Icon::Plus, 11.5, 8.0));
        assert!(inside(Icon::Plus, 12.5, 8.0));
        assert!(!inside(Icon::Plus, 10.3, 8.0));
        assert!(!inside(Icon::Plus, 13.7, 8.0));
    }

    #[test]
    fn svg_paths_flatten_like_svg() {
        // Relative and absolute commands, arcs and implicit lineto after a move.
        let paths = svg_path("M1 1 3 1v2h-2zM5 5a2 2 0 0 1 4 0");
        assert_eq!(paths.len(), 2);
        assert!(paths[0].1 && !paths[1].1);
        assert_eq!(
            &paths[0].0[..4],
            &[[1.0, 1.0], [3.0, 1.0], [3.0, 3.0], [1.0, 3.0]]
        );
        // A half circle over the chord from (5, 5) to (9, 5): the top is at y = 3.
        let top = paths[1].0.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
        assert!((top - 3.0).abs() < 0.01, "{top}");
        assert_eq!(paths[1].0.last(), Some(&[9.0, 5.0]));
    }

    #[test]
    fn contours_of_every_icon_union_cleanly() {
        let failed: Vec<Icon> = Icon::ALL
            .into_iter()
            .filter(|&icon| !crate::msdf::icon_union_resolves(icon))
            .collect();
        assert!(failed.is_empty(), "{failed:?}");
    }

    #[test]
    fn icon_keys_do_not_collide_with_text_keys() {
        use crate::test_support::{Rig, key_of};
        let rig = Rig::new(16, 8);
        let text = key_of(&rig.registry, 400, 'A');
        for icon in Icon::ALL {
            for hires in [false, true] {
                let key = GlyphKey::icon(icon, hires);
                assert_ne!(key, text);
                assert!(rig.registry.face_data(key.font).is_none());
                assert_ne!(key, GlyphKey::icon(icon, !hires));
            }
        }
        assert_eq!(text.as_icon(), None);
    }

    /// Writes a contact sheet of every icon, `sheet.pgm`, under the directory in
    /// `SLAM_ICON_PREVIEW`, each at hires size in a 128 px cell; a developer's aid for
    /// drawing icons.
    #[test]
    fn dump_preview_when_asked() {
        let Ok(dir) = std::env::var("SLAM_ICON_PREVIEW") else {
            return;
        };
        const CELL: usize = 128;
        const COLUMNS: usize = 8;
        let rows = Icon::ALL.len().div_ceil(COLUMNS);
        let (w, h) = (COLUMNS * CELL, rows * CELL);
        let mut sheet = vec![0u8; w * h];
        for (n, icon) in Icon::ALL.into_iter().enumerate() {
            let bitmap = generate_icon(GlyphKey::icon(icon, true)).unwrap().unwrap();
            let em = GlyphKey::icon(icon, true).em_px();
            let (bw, bh) = (
                bitmap.image.size.width as usize,
                bitmap.image.size.height as usize,
            );
            // Top-left of the grid in the cell, then of the bitmap relative to it.
            let ox = (n % COLUMNS) * CELL + (CELL - em as usize) / 2;
            let oy = (n / COLUMNS) * CELL + (CELL - em as usize) / 2;
            let top = (bitmap.offset[1] + em) as i64;
            for y in 0..bh {
                for x in 0..bw {
                    let i = (y * bw + x) * 4;
                    let p = &bitmap.image.pixels;
                    let (r, g, b) = (p[i], p[i + 1], p[i + 2]);
                    let median = f32::from(r.max(g).min(r.min(g).max(b))) / 255.0;
                    let cover = ((median - 0.5) * DISTANCE_RANGE as f32 + 0.5).clamp(0.0, 1.0);
                    let px = ox as i64 + bitmap.offset[0] as i64 + x as i64;
                    let py = oy as i64 + top + y as i64;
                    if px >= 0 && py >= 0 && (px as usize) < w && (py as usize) < h {
                        sheet[py as usize * w + px as usize] = (cover * 255.0) as u8;
                    }
                }
            }
        }
        let mut out = format!("P5\n{w} {h}\n255\n").into_bytes();
        out.extend(sheet);
        std::fs::write(format!("{dir}/sheet.pgm"), out).unwrap();
    }
}
