//! Art, scatter and pattern brushes on plain vector strokes (happypaint
//! `engine/vector/art-brush.ts`, v0.265.0).
//!
//! A brush is artwork: a few plain shapes in *brush space*, x running along
//! the path from 0 to `w`, y across it from −h/2 to h/2. A plain stroke with
//! [`PathStroke::art`] draws that artwork instead of a line:
//!
//! - **art**: stretched once along the whole path and bent to it;
//! - **pattern**: a tile repeated a whole number of times, bent to it;
//! - **scatter**: rigid copies placed along it, with optional random size,
//!   turn and distance from the path.
//!
//! The artwork's height becomes the stroke's width. The stroke keeps its own
//! copy, so a shape draws the same in any drawing. Drawing goes through
//! [`crate::appearance::paints_of`], like arrowheads.

use crate::arrowheads::HeadRole;
use crate::bezier::{Affine, FillRule, PathFill, PathSpec, PathStroke, Pt, StrokeKind, Subpath, WidthPoint, affine, flatten_subpath};
use crate::envelope::warp_subpath;
use crate::width_profile::width_at;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MAX_ART_SHAPES: usize = 64;
pub const MAX_ART_ANCHORS: usize = 4000;
/// Copies (scatter) or tiles (pattern) one subpath can draw.
pub const MAX_ART_COPIES: usize = 2000;
pub const SPACING_MIN: f64 = 0.1;
pub const SPACING_MAX: f64 = 10.0;
pub const SCATTER_MAX: f64 = 5.0;
pub const TURN_MAX: f64 = 180.0;
const TEXT_MAX: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArtKind {
    Art,
    Scatter,
    Pattern,
}

impl ArtKind {
    pub const ALL: [ArtKind; 3] = [ArtKind::Art, ArtKind::Scatter, ArtKind::Pattern];

    pub fn label(self) -> &'static str {
        match self {
            ArtKind::Art => "Art",
            ArtKind::Scatter => "Scatter",
            ArtKind::Pattern => "Pattern",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Colorize {
    /// Tints of the stroke colour: black becomes it, white stays white.
    Tint,
}

/// A brush. Always clean: reading one goes through [`sanitize_art`].
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StrokeArt {
    /// The brush in the drawing's list (or a built-in) it was copied from.
    pub id: String,
    pub name: String,
    pub kind: ArtKind,
    /// Plain single-paint shapes in brush space.
    pub shapes: Vec<PathSpec>,
    pub w: f64,
    pub h: f64,
    /// Absent = the artwork's own colours.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colorize: Option<Colorize>,
    /// Mirrored across the path.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub flip: bool,
    /// Scatter: from one copy to the next, in artwork widths. Absent = 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spacing: Option<f64>,
    /// Scatter: how far copies stray off the path, in stroke widths.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scatter: Option<f64>,
    /// Scatter: each copy's size varies by up to this fraction.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_jitter: Option<f64>,
    /// Scatter: each copy turns by up to ± this many degrees.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn: Option<f64>,
    /// Scatter: copies stay upright instead of turning with the path.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub upright: bool,
}

impl<'de> Deserialize<'de> for StrokeArt {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = Value::deserialize(d)?;
        sanitize_art(&v).ok_or_else(|| serde::de::Error::custom("not a brush"))
    }
}

/// Does this stroke draw a brush's artwork? (Plain strokes only.)
pub fn art_of(s: Option<&PathStroke>) -> Option<&StrokeArt> {
    let s = s.filter(|s| s.is_plain())?;
    s.art.as_deref().filter(|a| !a.shapes.is_empty() && a.w > 0.0 && a.h > 0.0)
}

fn within(v: Option<f64>, lo: f64, hi: f64) -> Option<f64> {
    v.filter(|v| v.is_finite()).map(|v| v.clamp(lo, hi))
}

fn short(s: &str) -> String {
    s.chars().take(TEXT_MAX).collect()
}

/// A stored brush, cleaned; `None` when it is not one.
pub fn sanitize_art(raw: &Value) -> Option<StrokeArt> {
    let num = |k: &str| raw.get(k).and_then(Value::as_f64);
    let text = |k: &str| raw.get(k).and_then(Value::as_str).unwrap_or_default();
    let yes = |k: &str| raw.get(k) == Some(&Value::Bool(true));
    let shapes = raw.get("shapes")?.as_array()?;
    let shapes = shapes.iter().take(MAX_ART_SHAPES).filter_map(|s| serde_json::from_value(s.clone()).ok()).collect();
    StrokeArt {
        id: text("id").into(),
        name: text("name").into(),
        kind: serde_json::from_value(raw.get("kind")?.clone()).ok()?,
        shapes,
        w: num("w")?,
        h: num("h")?,
        colorize: (text("colorize") == "tint").then_some(Colorize::Tint),
        flip: yes("flip"),
        spacing: num("spacing"),
        scatter: num("scatter"),
        size_jitter: num("sizeJitter"),
        turn: num("turn"),
        upright: yes("upright"),
    }
    .cleaned()
}

/// A clean brush list (the drawing's), the first of each id.
pub fn sanitize_art_list(raw: Option<&Value>) -> Vec<StrokeArt> {
    let mut out: Vec<StrokeArt> = Vec::new();
    for a in raw.and_then(Value::as_array).into_iter().flatten().filter_map(sanitize_art) {
        if !out.iter().any(|b| b.id == a.id) {
            out.push(a);
        }
    }
    out
}

/// One shape of a brush: its geometry and a plain paint, with no brush,
/// heads, links or marks of its own, and no pattern or colour field (a brush
/// bends its artwork, and those only follow affine maps).
fn plain_shape(s: PathSpec) -> PathSpec {
    let fill = s.fill.map(|mut f| {
        f.extra.remove("pattern");
        f.extra.remove("field");
        f
    });
    let stroke = s.stroke.map(|k| PathStroke {
        kind: Some(StrokeKind::Plain),
        art: None,
        start_head: None,
        end_head: None,
        widths: None,
        brush: None,
        swatch: None,
        ..k
    });
    PathSpec { subpaths: s.subpaths, fill, stroke, fill_rule: s.fill_rule, ..Default::default() }
}

impl StrokeArt {
    /// Every value in its range, defaults left out, shapes made plain;
    /// `None` when nothing is left to draw.
    pub fn cleaned(self) -> Option<StrokeArt> {
        let size = |v: f64| within(Some(v), 0.0, 1e6).filter(|v| *v > 0.0);
        let (w, h) = (size(self.w)?, size(self.h)?);
        let mut anchors = 0;
        let shapes: Vec<PathSpec> = self
            .shapes
            .into_iter()
            .take(MAX_ART_SHAPES)
            .take_while(|s| {
                anchors += s.subpaths.iter().map(|p| p.anchors.len()).sum::<usize>();
                anchors <= MAX_ART_ANCHORS
            })
            .map(plain_shape)
            .filter(|s| s.fill.is_some() || s.stroke.is_some())
            .collect();
        if shapes.is_empty() {
            return None;
        }
        let some = |v: f64| v != 0.0;
        Some(StrokeArt {
            id: if self.id.is_empty() { "brush".into() } else { short(&self.id) },
            name: if self.name.trim().is_empty() { "Brush".into() } else { short(self.name.trim()) },
            shapes,
            w,
            h,
            spacing: within(self.spacing, SPACING_MIN, SPACING_MAX).filter(|v| *v != 1.0),
            scatter: within(self.scatter, 0.0, SCATTER_MAX).filter(|v| some(*v)),
            size_jitter: within(self.size_jitter, 0.0, 1.0).filter(|v| some(*v)),
            turn: within(self.turn, 0.0, TURN_MAX).filter(|v| some(*v)),
            ..self
        })
    }
}

/// The outline box `[x, y, w, h]` of shapes, with half of each stroke's width.
fn shapes_box(specs: &[PathSpec]) -> Option<[f64; 4]> {
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for s in specs {
        let pad = s.stroke.as_ref().map_or(0.0, |k| k.size / 2.0);
        for p in s.subpaths.iter().flat_map(|sub| flatten_subpath(sub, 1.0)) {
            b = [b[0].min(p[0] - pad), b[1].min(p[1] - pad), b[2].max(p[0] + pad), b[3].max(p[1] + pad)];
        }
    }
    (b[2] > b[0] && b[3] > b[1]).then(|| [b[0], b[1], b[2] - b[0], b[3] - b[1]])
}

/// A brush from shapes: their paint `parts` (from `paints_of`) moved into
/// brush space. `None` when nothing painted has an area.
pub fn art_from_shapes(parts: &[PathSpec], kind: ArtKind, name: &str, id: &str) -> Option<StrokeArt> {
    let filled = |f: &PathFill| f.opacity > 0.0;
    let lined = |s: &PathStroke| s.is_plain() && s.size > 0.0 && s.opacity > 0.0;
    let plain: Vec<PathSpec> =
        parts.iter().filter(|p| p.fill.as_ref().is_some_and(filled) || p.stroke.as_ref().is_some_and(lined)).cloned().collect();
    let b = shapes_box(&plain)?;
    let m = Affine { e: -b[0], f: -(b[1] + b[3] / 2.0), ..Default::default() };
    StrokeArt {
        id: id.into(),
        name: name.into(),
        kind,
        shapes: plain.iter().map(|p| affine(p, &m)).collect(),
        w: b[2],
        h: b[3],
        colorize: None,
        flip: false,
        spacing: None,
        scatter: None,
        size_jitter: None,
        turn: None,
        upright: false,
    }
    .cleaned()
}

// ── The path as a ribbon ──

struct Ribbon {
    pts: Vec<Pt>,
    /// Arc length at each point.
    at: Vec<f64>,
    /// Normal at each point (left of travel, y down), longer round a corner.
    nrm: Vec<Pt>,
    len: f64,
    closed: bool,
}

/// A place on the ribbon: the point, the normal and the tangent.
struct Spot {
    p: Pt,
    n: Pt,
    t: Pt,
}

fn dist(a: Pt, b: Pt) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn lerp(a: Pt, b: Pt, u: f64) -> Pt {
    [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u]
}

impl Ribbon {
    fn new(sub: &Subpath) -> Option<Self> {
        let mut pts = flatten_subpath(sub, 2.0);
        pts.dedup_by(|b, a| dist(*a, *b) <= 1e-6);
        let closed = sub.closed && pts.len() >= 3;
        if closed && dist(pts[0], pts[pts.len() - 1]) > 1e-6 {
            pts.push(pts[0]);
        }
        let mut at = vec![0.0];
        let mut len = 0.0;
        let mut seg = Vec::with_capacity(pts.len());
        for w in pts.windows(2) {
            let l = dist(w[0], w[1]);
            len += l;
            at.push(len);
            seg.push([-(w[1][1] - w[0][1]) / l, (w[1][0] - w[0][0]) / l]);
        }
        if !len.is_finite() || len <= 1e-6 {
            return None;
        }
        let last = seg.len() - 1;
        let nrm = (0..pts.len())
            .map(|i| {
                let a = if i > 0 { seg[i - 1] } else { seg[if closed { last } else { 0 }] };
                let b = if i <= last { seg[i] } else { seg[if closed { 0 } else { last }] };
                let (x, y) = (a[0] + b[0], a[1] + b[1]);
                let l = x.hypot(y);
                if l < 1e-6 {
                    return b;
                }
                // Keeps the ribbon's width round a corner (a miter, up to 2×).
                let (x, y) = (x / l, y / l);
                let c = x * b[0] + y * b[1];
                let k = if c > 0.5 { 1.0 / c } else { 2.0 };
                [x * k, y * k]
            })
            .collect();
        Some(Self { pts, at, nrm, len, closed })
    }

    /// Where arc length `s` is. Past an open end the ribbon runs on straight.
    fn along(&self, s: f64) -> Spot {
        let n = self.pts.len();
        let s = if self.closed { s.rem_euclid(self.len) } else { s };
        let tangent = |i: usize| {
            let (a, b, l) = (self.pts[i], self.pts[i + 1], self.at[i + 1] - self.at[i]);
            [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
        };
        if s <= 0.0 || s >= self.len {
            let (i, from, d) = if s <= 0.0 { (0, self.pts[0], s) } else { (n - 2, self.pts[n - 1], s - self.len) };
            let t = tangent(i);
            return Spot { p: [from[0] + t[0] * d, from[1] + t[1] * d], n: [-t[1], t[0]], t };
        }
        let i = self.at.partition_point(|a| *a <= s).clamp(1, n - 1) - 1;
        let u = (s - self.at[i]) / (self.at[i + 1] - self.at[i]);
        Spot { p: lerp(self.pts[i], self.pts[i + 1], u), n: lerp(self.nrm[i], self.nrm[i + 1], u), t: tangent(i) }
    }
}

// ── The artwork along it ──

/// xorshift32, as happypaint's scatter draws from (0..1).
fn rng(seed: u32) -> impl FnMut() -> f64 {
    let mut s = if seed == 0 { 0x9e37_79b9 } else { seed };
    move || {
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        f64::from(s) / 4_294_967_296.0
    }
}

struct Piece<'a> {
    subpaths: &'a [Subpath],
    /// Its paint, with no geometry.
    paint: PathSpec,
    /// Its middle along the artwork.
    cx: f64,
}

struct Layout<'a> {
    art: &'a StrokeArt,
    pieces: Vec<Piece<'a>>,
    /// Page px per brush-space unit.
    k: f64,
    widths: &'a [WidthPoint],
}

impl Layout<'_> {
    /// The artwork bent along the ribbon: brush-space 0..w maps to arc
    /// lengths `s0`..`s0 + len`.
    fn bent(&self, r: &Ribbon, s0: f64, len: f64, out: &mut Vec<PathSpec>) {
        let sx = len / self.art.w;
        let sy = if self.art.flip { -self.k } else { self.k };
        // From (arc length, distance off the path) to the page.
        let map = |[s, y]: Pt| {
            let g = r.along(s);
            let w = if self.widths.is_empty() { 1.0 } else { width_at(self.widths, (s / r.len).clamp(0.0, 1.0)) };
            [g.p[0] + g.n[0] * y * w, g.p[1] + g.n[1] * y * w]
        };
        let to_path = Affine { a: sx, d: sy, e: s0, ..Default::default() };
        for piece in &self.pieces {
            // The paint takes the local frame at the piece's middle: turned
            // to the path, at the brush's scale.
            let (g, k, cx) = (r.along(s0 + piece.cx * sx), self.k, piece.cx);
            let frame = Affine {
                a: g.t[0] * k,
                b: g.t[1] * k,
                c: g.n[0] * sy,
                d: g.n[1] * sy,
                e: g.p[0] - g.t[0] * k * cx,
                f: g.p[1] - g.t[1] * k * cx,
            };
            let flat = affine(&PathSpec { subpaths: piece.subpaths.to_vec(), ..Default::default() }, &to_path);
            let subpaths = flat.subpaths.iter().map(|s| warp_subpath(s, map, false)).collect();
            out.push(PathSpec { subpaths, ..affine(&piece.paint, &frame) });
        }
    }

    fn scattered(&self, r: &Ribbon, seed: u32, out: &mut Vec<PathSpec>) {
        let (art, k) = (self.art, self.k);
        let mut rand = rng(seed);
        let step = (art.w * k * art.spacing.unwrap_or(1.0)).max(0.5);
        let n = ((r.len / step) as usize + usize::from(!r.closed)).clamp(1, MAX_ART_COPIES);
        // Spread evenly: an open path has a copy at each end.
        let (start, gap) = match (r.closed, n) {
            (true, _) => (0.0, r.len / n as f64),
            (false, 1) => (r.len / 2.0, 0.0),
            (false, _) => (0.0, r.len / (n - 1) as f64),
        };
        let mut jitter = |by: Option<f64>| by.unwrap_or(0.0) * (rand() * 2.0 - 1.0);
        for i in 0..n {
            let g = r.along(start + i as f64 * gap);
            let size = k * (1.0 + jitter(art.size_jitter));
            let off = jitter(art.scatter) * art.h * k;
            let turn = jitter(art.turn).to_radians();
            let angle = if art.upright { turn } else { g.t[1].atan2(g.t[0]) + turn };
            let (sin, cos) = (angle.sin() * size, angle.cos() * size);
            let fy = if art.flip { -1.0 } else { 1.0 };
            let l = g.n[0].hypot(g.n[1]);
            let nn = if l > 0.0 { l } else { 1.0 };
            let mid = art.w / 2.0;
            // The artwork's middle goes on the point.
            let m = Affine {
                a: cos,
                b: sin,
                c: -sin * fy,
                d: cos * fy,
                e: g.p[0] + g.n[0] / nn * off - cos * mid,
                f: g.p[1] + g.n[1] / nn * off - sin * mid,
            };
            out.extend(art.shapes.iter().map(|s| affine(s, &m)));
        }
    }
}

fn tint(c: [f32; 3], to: [f32; 3]) -> [f32; 3] {
    let l = 0.299 * f64::from(c[0]) + 0.587 * f64::from(c[1]) + 0.114 * f64::from(c[2]);
    // Rounded, so that white stays exactly white.
    let l = (l * 1e9).round() / 1e9;
    to.map(|t| (f64::from(t) + (1.0 - f64::from(t)) * l) as f32)
}

fn recolour(p: &mut PathSpec, to: [f32; 3]) {
    if let Some(f) = &mut p.fill {
        f.color = tint(f.color, to);
        for s in f.gradient.iter_mut().flat_map(|g| &mut g.stops) {
            s.color = tint(s.color, to);
        }
    }
    if let Some(s) = &mut p.stroke {
        s.color = tint(s.color, to);
    }
}

/// The artwork stroke `s` draws along `subs` (the drawn outline); empty for a
/// stroke without a brush.
pub fn art_shapes(subs: &[Subpath], s: &PathStroke) -> Vec<PathSpec> {
    let mut out = Vec::new();
    let Some(art) = art_of(Some(s)) else { return out };
    let k = s.size / art.h;
    if !(k.is_finite() && k > 0.0 && s.opacity > 0.0) {
        return out;
    }
    let pieces = art
        .shapes
        .iter()
        .map(|p| Piece {
            subpaths: &p.subpaths,
            paint: PathSpec { subpaths: Vec::new(), ..p.clone() },
            cx: shapes_box(std::slice::from_ref(p)).map_or(art.w / 2.0, |b| b[0] + b[2] / 2.0),
        })
        .collect();
    let lay = Layout { art, pieces, k, widths: s.widths.as_deref().unwrap_or_default() };
    for (i, sub) in subs.iter().enumerate() {
        let Some(r) = Ribbon::new(sub) else { continue };
        match art.kind {
            ArtKind::Art => lay.bent(&r, 0.0, r.len, &mut out),
            ArtKind::Pattern => {
                let n = ((r.len / (art.w * k) + 0.5).floor() as usize).clamp(1, MAX_ART_COPIES);
                let each = r.len / n as f64;
                (0..n).for_each(|i| lay.bent(&r, i as f64 * each, each, &mut out));
            }
            ArtKind::Scatter => lay.scattered(&r, s.seed.unwrap_or(1).wrapping_add((i as u32).wrapping_mul(7919)), &mut out),
        }
    }
    if art.colorize == Some(Colorize::Tint) {
        out.iter_mut().for_each(|p| recolour(p, s.color));
    }
    out
}

/// A part whose stroke has a brush, as the parts that draw it: its fill (if
/// any) under the artwork. They carry no effects: the drawn geometry is
/// already in them.
pub(crate) fn art_parts(part: PathSpec) -> Vec<PathSpec> {
    let Some(s) = part.stroke.as_ref().filter(|s| art_of(Some(s)).is_some()) else { return vec![part] };
    let shapes = art_shapes(&crate::corners::geometry_of(&part), s);
    let opacity = s.opacity.clamp(0.0, 1.0);
    let bare = PathSpec { subpaths: Vec::new(), stroke: None, fill: None, effects: None, appearance: None, ..part.clone() };
    let mut out = Vec::with_capacity(shapes.len() + 1);
    if part.fill.is_some() {
        out.push(PathSpec { stroke: None, ..part });
    }
    out.extend(shapes.into_iter().enumerate().map(|(i, p)| PathSpec {
        subpaths: p.subpaths,
        fill: p.fill,
        stroke: p.stroke,
        fill_rule: Some(p.fill_rule.unwrap_or(FillRule::Evenodd)),
        head: HeadRole::Art { first: i == 0, opacity },
        ..bare.clone()
    }));
    out
}

// ── Options ──

/// One change to a brush's options; the artwork itself stays.
#[derive(Clone, Debug, PartialEq)]
pub enum ArtChange {
    Name(String),
    Tint(bool),
    Flip(bool),
    Spacing(f64),
    Scatter(f64),
    SizeJitter(f64),
    Turn(f64),
    Upright(bool),
}

impl StrokeArt {
    /// The brush with one option changed, in its range.
    pub fn with(&self, change: &ArtChange) -> StrokeArt {
        let mut a = self.clone();
        match change {
            ArtChange::Name(n) if n.trim().is_empty() => {}
            ArtChange::Name(n) => a.name = n.clone(),
            ArtChange::Tint(on) => a.colorize = on.then_some(Colorize::Tint),
            ArtChange::Flip(on) => a.flip = *on,
            ArtChange::Spacing(v) => a.spacing = Some(*v),
            ArtChange::Scatter(v) => a.scatter = Some(*v),
            ArtChange::SizeJitter(v) => a.size_jitter = Some(*v),
            ArtChange::Turn(v) => a.turn = Some(*v),
            ArtChange::Upright(on) => a.upright = *on,
        }
        a.cleaned().unwrap_or_else(|| self.clone())
    }
}
