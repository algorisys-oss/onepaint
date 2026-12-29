//! Distort (happypaint `engine/vector/envelope.ts`, v0.261.0): Illustrator's
//! Free Distort, Perspective and Envelope mesh as a live effect.
//!
//! An envelope is a grid laid over a rectangle (`frame`: the unit square
//! mapped onto the page, so it survives any move, turn or shear). Its points
//! start evenly spaced; dragging them bends everything inside:
//! - **free**: four corners, bilinear;
//! - **perspective**: four corners, projective: straight lines stay straight;
//! - **mesh**: a smooth surface through (rows + 1) × (cols + 1) points
//!   (tensor-product Catmull-Rom).
//!
//! [`crate::corners::geometry_of`] applies it last, so everything that draws,
//! exports or hit-tests sees the bent outline while point editing keeps the
//! clean points. Each segment is sampled, mapped and refitted with cubics
//! within a quarter pixel. Shapes distorted together share one grid (the same
//! `group`) and bend as one piece.

use serde::{Deserialize, Serialize};

use crate::bezier::{Affine, AnchorKind, Extra, PathAnchor, PathSpec, Pt, Subpath, cubic_at, segment_controls};
use crate::effects::ShapeEffect;
use crate::fit::fit_cubics;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EnvelopeMode {
    #[default]
    Free,
    Perspective,
    Mesh,
}

fn one() -> usize {
    1
}

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Envelope {
    pub mode: EnvelopeMode,
    /// The unit square to the rectangle the grid was laid over, document px.
    pub frame: Affine,
    /// Cells down and across (1 × 1 unless a mesh).
    #[serde(default = "one")]
    pub rows: usize,
    #[serde(default = "one")]
    pub cols: usize,
    /// (rows + 1) × (cols + 1) points, row by row from the top left.
    #[serde(with = "points")]
    pub pts: Vec<Pt>,
    /// Shapes distorted together share it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
    /// Keys onepaint does not model, kept for the round trip.
    #[serde(flatten)]
    pub extra: Extra,
}

/// happypaint stores points as `{x, y}`.
mod points {
    use super::Pt;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Serialize, Deserialize)]
    struct Xy {
        x: f64,
        y: f64,
    }

    pub fn serialize<S: Serializer>(pts: &[Pt], s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(pts.iter().map(|p| Xy { x: p[0], y: p[1] }))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Pt>, D::Error> {
        Ok(Vec::<Xy>::deserialize(d)?.into_iter().map(|p| [p.x, p.y]).collect())
    }
}

/// Most cells a mesh may have on a side.
pub const MAX_MESH: usize = 8;
/// How closely the refitted outline follows the exact warp, document px.
const FIT_TOL: f64 = 0.25;

/// The shape's envelope, if one is on and usable.
pub fn envelope_of(spec: &PathSpec) -> Option<&Envelope> {
    spec.effects.iter().flatten().find_map(|e| match e {
        ShapeEffect::Envelope(e) if !e.hidden && e.valid() => Some(e),
        _ => None,
    })
}

/// The frame of an axis-aligned box `[x, y, w, h]`.
pub fn box_frame(b: [f64; 4]) -> Affine {
    Affine { a: b[2].max(1e-6), b: 0.0, c: 0.0, d: b[3].max(1e-6), e: b[0], f: b[1] }
}

impl Envelope {
    /// One that changes nothing yet: its points evenly spaced.
    pub fn flat(frame: Affine, mode: EnvelopeMode, rows: usize, cols: usize) -> Self {
        let cells = |n: usize| if mode == EnvelopeMode::Mesh { n.clamp(1, MAX_MESH) } else { 1 };
        let mut out =
            Self { mode, frame, rows: cells(rows), cols: cells(cols), pts: vec![], group: None, hidden: false, extra: Extra::new() };
        out.pts = out.knots().map(|uv| frame.apply(uv)).collect();
        out
    }

    /// Cells down and across: a mesh's, else one.
    fn cells(&self) -> (usize, usize) {
        if self.mode == EnvelopeMode::Mesh { (self.rows, self.cols) } else { (1, 1) }
    }

    /// Where each point sits in the unit square when nothing is bent.
    fn knots(&self) -> impl Iterator<Item = Pt> + use<> {
        let (r, c) = self.cells();
        (0..=r).flat_map(move |i| (0..=c).map(move |j| [j as f64 / c as f64, i as f64 / r as f64]))
    }

    /// Can it be used: the right number of points, all of it finite?
    pub fn valid(&self) -> bool {
        let (r, c) = self.cells();
        let f = &self.frame;
        (1..=MAX_MESH).contains(&r)
            && (1..=MAX_MESH).contains(&c)
            && self.pts.len() == (r + 1) * (c + 1)
            && [f.a, f.b, f.c, f.d, f.e, f.f].iter().all(|v| v.is_finite())
            && (f.a * f.d - f.b * f.c).abs() >= 1e-9
            && self.pts.iter().flatten().all(|v| v.is_finite())
    }

    /// Under an affine map of the shape: the grid moves with it, so the bent
    /// shape takes exactly the same map.
    pub fn affine(&self, m: &Affine) -> Self {
        let mut out = Self { frame: m.then_after(&self.frame), pts: self.pts.iter().map(|p| m.apply(*p)).collect(), ..self.clone() };
        // On a Perspective Grid plane (happypaint v0.270.0) the mark moves too.
        if let Some(plane) = out.extra.remove("plane")
            && let Some(moved) = affine_plane(plane, m)
        {
            out.extra.insert("plane".into(), moved);
        }
        out
    }

    /// The same distortion on another grid, keeping the look as far as that
    /// grid can: each new point is where the old warp put it.
    pub fn relattice(&self, mode: EnvelopeMode, rows: usize, cols: usize) -> Self {
        let mut next = Self::flat(self.frame, mode, rows, cols);
        let warp = Warp::new(self);
        next.pts = next.knots().map(|uv| warp.at(uv)).collect();
        next.group.clone_from(&self.group);
        next.hidden = self.hidden;
        next
    }

    /// The grid's lines on the page, sampled along the warp.
    pub fn lines(&self) -> Vec<Vec<Pt>> {
        const SAMPLES: usize = 24;
        let warp = Warp::new(self);
        let (r, c) = self.cells();
        let along = |f: &dyn Fn(f64) -> Pt| (0..=SAMPLES).map(|s| warp.at(f(s as f64 / SAMPLES as f64))).collect();
        let rows = (0..=r).map(|i| along(&|t| [t, i as f64 / r as f64]));
        let cols = (0..=c).map(|j| along(&|t| [j as f64 / c as f64, t]));
        rows.chain(cols).collect()
    }
}

/// A Perspective Grid mark under an affine map (`affinePlane`): the plane
/// takes the map on the page side, its basis the inverse on the shape side.
fn affine_plane(mark: serde_json::Value, m: &Affine) -> Option<serde_json::Value> {
    #[derive(Serialize, Deserialize)]
    struct Mark {
        h: [f64; 9],
        n: [f64; 3],
        basis: Affine,
        #[serde(flatten)]
        rest: Extra,
    }
    let mut p: Mark = serde_json::from_value(mark).ok()?;
    let lift = |c: &[f64]| [m.a * c[0] + m.c * c[1] + m.e * c[2], m.b * c[0] + m.d * c[1] + m.f * c[2], c[2]];
    for col in p.h.as_chunks_mut::<3>().0 {
        *col = lift(col);
    }
    p.n = lift(&p.n);
    p.basis = p.basis.then_after(&m.inverse()?);
    serde_json::to_value(p).ok()
}

/// The projective map taking the unit square to the quad (top left, top
/// right, bottom left, bottom right): Heckbert's square → quad.
fn square_to_quad(p: &[Pt]) -> Option<[f64; 8]> {
    let [p00, p10, p01, p11] = p.first_chunk::<4>()?;
    let (dx1, dx2) = (p10[0] - p11[0], p01[0] - p11[0]);
    let (dy1, dy2) = (p10[1] - p11[1], p01[1] - p11[1]);
    let (sx, sy) = (p00[0] - p10[0] + p11[0] - p01[0], p00[1] - p10[1] + p11[1] - p01[1]);
    let (mut g, mut h) = (0.0, 0.0);
    if sx.abs() > 1e-9 || sy.abs() > 1e-9 {
        let den = dx1 * dy2 - dx2 * dy1;
        if den.abs() < 1e-12 {
            return None;
        }
        g = (sx * dy2 - dx2 * sy) / den;
        h = (dx1 * sy - sx * dy1) / den;
    }
    Some([
        p10[0] - p00[0] + g * p10[0],
        p01[0] - p00[0] + h * p01[0],
        p00[0],
        p10[1] - p00[1] + g * p10[1],
        p01[1] - p00[1] + h * p01[1],
        p00[1],
        g,
        h,
    ])
}

fn mix(a: Pt, b: Pt, t: f64) -> Pt {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// Catmull-Rom through `q` at `t` in the span from q[1] to q[2].
fn catmull_rom(q: [Pt; 4], t: f64) -> Pt {
    let f = |k: usize| {
        let [a, b, c, d] = q.map(|p| p[k]);
        0.5 * (2.0 * b + (c - a) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t + (3.0 * b - a - 3.0 * c + d) * t * t * t)
    };
    [f(0), f(1)]
}

/// A valid envelope, ready to map points.
pub struct Warp<'a> {
    env: &'a Envelope,
    quad: Option<[f64; 8]>,
    to_unit: Affine,
}

impl<'a> Warp<'a> {
    pub fn new(env: &'a Envelope) -> Self {
        let quad = if env.mode == EnvelopeMode::Perspective { square_to_quad(&env.pts) } else { None };
        Self { env, quad, to_unit: env.frame.inverse().unwrap_or_default() }
    }

    /// Where a point of the page goes.
    pub fn map(&self, p: Pt) -> Pt {
        self.at(self.to_unit.apply(p))
    }

    /// Where (across, down) in the unit square goes; past its sides the edge
    /// cells carry on.
    pub fn at(&self, [u, v]: Pt) -> Pt {
        if let Some(q) = &self.quad {
            let w = q[6] * u + q[7] * v + 1.0;
            if w.abs() > 1e-9 {
                return [(q[0] * u + q[1] * v + q[2]) / w, (q[3] * u + q[4] * v + q[5]) / w];
            }
            // A quad folded through itself: the free map.
        }
        let p = &self.env.pts;
        let (rows, cols) = self.env.cells();
        if (rows, cols) == (1, 1) {
            return mix(mix(p[0], p[1], u), mix(p[2], p[3], u), v);
        }
        // A point of the grid, carried on in a line one step past each edge.
        let ext = |a: Pt, b: Pt| [2.0 * a[0] - b[0], 2.0 * a[1] - b[1]];
        let across = |i: usize, j: isize| {
            let q = |j: usize| p[i * (cols + 1) + j];
            match usize::try_from(j) {
                Err(_) => ext(q(0), q(1)),
                Ok(j) if j > cols => ext(q(cols), q(cols - 1)),
                Ok(j) => q(j),
            }
        };
        let grid = |i: isize, j: isize| match usize::try_from(i) {
            Err(_) => ext(across(0, j), across(1, j)),
            Ok(i) if i > rows => ext(across(rows, j), across(rows - 1, j)),
            Ok(i) => across(i, j),
        };
        let cell = |t: f64, n: usize| {
            let f = t * n as f64;
            let i = f.floor().clamp(0.0, n as f64 - 1.0);
            (i as isize, f - i)
        };
        let ((j, s), (i, t)) = (cell(u, cols), cell(v, rows));
        let row = |i: isize| catmull_rom([-1, 0, 1, 2].map(|k| grid(i, j + k)), s);
        catmull_rom([-1, 0, 1, 2].map(|k| row(i + k)), t)
    }
}

fn unit(a: Pt, b: Pt) -> Option<Pt> {
    let (x, y) = (b[0] - a[0], b[1] - a[1]);
    let l = x.hypot(y);
    (l > 1e-9).then(|| [x / l, y / l])
}

/// One subpath through any smooth map of the page, refitted with cubics.
/// `keep_straight`: the map keeps straight lines straight, so a straight
/// segment stays one segment.
pub fn warp_subpath(sub: &Subpath, map: impl Fn(Pt) -> Pt, keep_straight: bool) -> Subpath {
    let n = sub.anchors.len();
    let mut ends: Vec<PathAnchor> = sub
        .anchors
        .iter()
        .map(|a| {
            let p = map([a.x, a.y]);
            PathAnchor { x: p[0], y: p[1], kind: a.kind, ..Default::default() }
        })
        .collect();
    let segs = if n < 2 { 0 } else { n - usize::from(!sub.closed) };
    let mut anchors = Vec::with_capacity(n);
    let mut added: Vec<Vec<PathAnchor>> = vec![Vec::new(); n];
    for (s, mids) in added.iter_mut().enumerate().take(segs) {
        let next = (s + 1) % n;
        let (a, b) = (&sub.anchors[s], &sub.anchors[next]);
        if keep_straight && !a.has_out() && !b.has_in() {
            continue;
        }
        let c = segment_controls(a, b);
        let (from, to) = ([ends[s].x, ends[s].y], [ends[next].x, ends[next].y]);
        // Dense enough for the fit, by the control polygon's length.
        let len: f64 = c.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
        let k = ((len / 3.0).ceil() as usize).clamp(8, 256);
        let mut pts: Vec<Pt> = (0..=k).map(|i| map(cubic_at(&c, i as f64 / k as f64))).collect();
        (pts[0], pts[k]) = (from, to);
        const EPS: f64 = 1e-3;
        let leaving = unit(from, map(cubic_at(&c, EPS)));
        let arriving = unit(to, map(cubic_at(&c, 1.0 - EPS)));
        let cubics = fit_cubics(&pts, FIT_TOL, leaving, arriving, None);
        let (Some(first), Some(last)) = (cubics.first(), cubics.last()) else { continue };
        let off = |p: Pt, o: Pt| (Some(p[0] - o[0]), Some(p[1] - o[1]));
        (ends[s].out_x, ends[s].out_y) = off(first[1], first[0]);
        (ends[next].in_x, ends[next].in_y) = off(last[2], last[3]);
        mids.extend(cubics.windows(2).map(|w| {
            let (cur, nxt) = (&w[0], &w[1]);
            let ((in_x, in_y), (out_x, out_y)) = (off(cur[2], cur[3]), off(nxt[1], nxt[0]));
            PathAnchor { x: cur[3][0], y: cur[3][1], kind: AnchorKind::Smooth, in_x, in_y, out_x, out_y, radius: None }
        }));
    }
    for (end, mids) in ends.into_iter().zip(added) {
        anchors.push(end);
        anchors.extend(mids);
    }
    Subpath { anchors, closed: sub.closed }
}

/// `subs` bent by a valid envelope.
pub fn envelope_subpaths(subs: &[Subpath], e: &Envelope) -> Vec<Subpath> {
    let warp = Warp::new(e);
    subs.iter().map(|s| warp_subpath(s, |p| warp.map(p), e.mode == EnvelopeMode::Perspective)).collect()
}
