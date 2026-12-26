//! SVG import as vector shapes (happypaint `storage/svg-import.ts`, spec 66
//! V6): paths and basic shapes with their transforms, presentation styles
//! (attributes and `style=""`; no CSS sheets), linear and radial gradients,
//! `<use>` (a `<symbol>` becomes a symbol copy), groups (the shape tree)
//! and `clip-path` (a clip group). Text, images, patterns, masks, filters
//! and markers are dropped. Pure: the caller names, scales and places.

use crate::select::geometry_box;
use crate::tree::{Group, VectorNode};
use onepaint_stroke::arrowheads::{ArrowHead, ArrowHeadKind, HEAD_SCALE_MAX, HEAD_SCALE_MIN};
use onepaint_stroke::bezier::{
    Affine, AnchorKind, FillRule, Gradient, GradientKind, GradientStop, LineCap, LineJoin, PathAnchor, PathFill, PathSpec, PathStroke,
    Spread, StrokeKind, Subpath, SymbolLink, XY, affine,
};
use roxmltree::{Document, Node};
use std::collections::HashMap;

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum SvgImportError {
    #[error("That file is not an SVG drawing")]
    NotSvg,
}

/// What an SVG holds, in its own (root-mapped) pixels.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SvgImport {
    pub specs: Vec<PathSpec>,
    pub tree: Option<Vec<VectorNode>>,
    /// The drawing's size (width × height after the viewBox mapping).
    pub width: f64,
    pub height: f64,
    /// Text and image elements left out.
    pub skipped: usize,
}

// ── Path data ───────────────────────────────────────────────────────────

struct Lexer<'a> {
    s: &'a [u8],
    i: usize,
}

impl<'a> Lexer<'a> {
    fn new(s: &'a str) -> Self {
        Self { s: s.as_bytes(), i: 0 }
    }

    fn skip(&mut self) {
        while self.i < self.s.len() && (self.s[self.i].is_ascii_whitespace() || self.s[self.i] == b',') {
            self.i += 1;
        }
    }

    fn command(&mut self) -> Option<u8> {
        self.skip();
        let c = *self.s.get(self.i)?;
        if b"MmLlHhVvCcSsQqTtAaZz".contains(&c) {
            self.i += 1;
            Some(c)
        } else {
            None
        }
    }

    /// The next number, if one starts here.
    fn number(&mut self) -> Option<f64> {
        self.skip();
        let start = self.i;
        let mut j = self.i;
        let b = |k: usize| self.s.get(k).copied().unwrap_or(0);
        if matches!(b(j), b'+' | b'-') {
            j += 1;
        }
        let digits = |j: &mut usize| {
            let s = *j;
            while b(*j).is_ascii_digit() {
                *j += 1;
            }
            *j > s
        };
        let int = digits(&mut j);
        let mut frac = false;
        if b(j) == b'.' {
            j += 1;
            frac = digits(&mut j);
        }
        if !int && !frac {
            return None;
        }
        if matches!(b(j), b'e' | b'E') {
            let mut k = j + 1;
            if matches!(b(k), b'+' | b'-') {
                k += 1;
            }
            if b(k).is_ascii_digit() {
                j = k;
                digits(&mut j);
            }
        }
        let v = std::str::from_utf8(&self.s[start..j]).ok()?.parse().ok()?;
        self.i = j;
        Some(v)
    }

    /// An arc flag: one `0` or `1`, even run together (`01100`).
    fn flag(&mut self) -> Option<bool> {
        self.skip();
        let c = *self.s.get(self.i)?;
        let v = match c {
            b'0' => false,
            b'1' => true,
            _ => return None,
        };
        self.i += 1;
        Some(v)
    }

    fn numbers<const N: usize>(&mut self) -> Option<[f64; N]> {
        let mut out = [0.0; N];
        for v in &mut out {
            *v = self.number()?;
        }
        Some(out)
    }
}

/// Builds subpaths with handles stored relative to their anchors.
#[derive(Default)]
struct SubBuilder {
    done: Vec<Subpath>,
    cur: Vec<PathAnchor>,
}

impl SubBuilder {
    fn finish(&mut self, closed: bool) {
        let mut a = std::mem::take(&mut self.cur);
        if closed && a.len() > 1 {
            let (f, l) = (a[0], a[a.len() - 1]);
            if (f.x - l.x).abs() < 1e-6 && (f.y - l.y).abs() < 1e-6 {
                // The closing point is the start: its in-handle moves there.
                a[0].in_x = l.in_x;
                a[0].in_y = l.in_y;
                a.pop();
            }
        }
        for p in &mut a {
            if p.has_in() && p.has_out() {
                let (i, o) = (p.in_handle(), p.out_handle());
                let cross = i[0] * o[1] - i[1] * o[0];
                let dot = i[0] * o[0] + i[1] * o[1];
                let len = i[0].hypot(i[1]) * o[0].hypot(o[1]);
                if len > 0.0 && cross.abs() <= 1e-6 * len && dot < 0.0 {
                    p.kind = AnchorKind::Smooth;
                }
            }
        }
        if a.len() >= 2 || (closed && !a.is_empty()) {
            self.done.push(Subpath { anchors: a, closed });
        }
    }

    fn move_to(&mut self, p: [f64; 2]) {
        self.finish(false);
        self.cur.push(PathAnchor::corner(p[0], p[1]));
    }

    fn ensure(&mut self, from: [f64; 2]) {
        if self.cur.is_empty() {
            self.cur.push(PathAnchor::corner(from[0], from[1]));
        }
    }

    fn line_to(&mut self, from: [f64; 2], p: [f64; 2]) {
        self.ensure(from);
        self.cur.push(PathAnchor::corner(p[0], p[1]));
    }

    fn cubic_to(&mut self, from: [f64; 2], c1: [f64; 2], c2: [f64; 2], p: [f64; 2]) {
        self.ensure(from);
        if let Some(last) = self.cur.last_mut() {
            last.out_x = Some(c1[0] - last.x);
            last.out_y = Some(c1[1] - last.y);
        }
        let mut a = PathAnchor::corner(p[0], p[1]);
        a.in_x = Some(c2[0] - p[0]);
        a.in_y = Some(c2[1] - p[1]);
        self.cur.push(a);
    }
}

/// An SVG elliptical arc as cubic pieces (c1, c2, end), each at most 90°
/// (SVG appendix B.2.4). Radii too small to reach are scaled up; a zero
/// radius is a straight line.
pub fn arc_to_cubics(p0: [f64; 2], rx: f64, ry: f64, phi_deg: f64, large: bool, sweep: bool, p1: [f64; 2]) -> Vec<[[f64; 2]; 3]> {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx < 1e-12 || ry < 1e-12 {
        return vec![[p0, p1, p1]];
    }
    if (p0[0] - p1[0]).abs() < 1e-12 && (p0[1] - p1[1]).abs() < 1e-12 {
        return Vec::new();
    }
    let phi = phi_deg.to_radians();
    let (cs, sn) = (phi.cos(), phi.sin());
    let (dx, dy) = ((p0[0] - p1[0]) / 2.0, (p0[1] - p1[1]) / 2.0);
    let (x1, y1) = (cs * dx + sn * dy, -sn * dx + cs * dy);
    let lam = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
    if lam > 1.0 {
        let k = lam.sqrt();
        rx *= k;
        ry *= k;
    }
    let num = (rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1).max(0.0);
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let mut co = if den > 0.0 { (num / den).sqrt() } else { 0.0 };
    if large == sweep {
        co = -co;
    }
    let (cxp, cyp) = (co * rx * y1 / ry, -co * ry * x1 / rx);
    let (cx, cy) = (cs * cxp - sn * cyp + (p0[0] + p1[0]) / 2.0, sn * cxp + cs * cyp + (p0[1] + p1[1]) / 2.0);
    let ang = |ux: f64, uy: f64, vx: f64, vy: f64| {
        let a = (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
        if a.is_nan() { 0.0 } else { a }
    };
    let t1 = ang(1.0, 0.0, (x1 - cxp) / rx, (y1 - cyp) / ry);
    let mut dt = ang((x1 - cxp) / rx, (y1 - cyp) / ry, (-x1 - cxp) / rx, (-y1 - cyp) / ry);
    if !sweep && dt > 0.0 {
        dt -= std::f64::consts::TAU;
    } else if sweep && dt < 0.0 {
        dt += std::f64::consts::TAU;
    }
    let n = (dt.abs() / std::f64::consts::FRAC_PI_2 - 1e-9).ceil().max(1.0) as usize;
    let step = dt / n as f64;
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    let at = |t: f64| {
        let (x, y) = (rx * t.cos(), ry * t.sin());
        [cs * x - sn * y + cx, sn * x + cs * y + cy]
    };
    let deriv = |t: f64| {
        let (x, y) = (-rx * t.sin(), ry * t.cos());
        [cs * x - sn * y, sn * x + cs * y]
    };
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let (a, b) = (t1 + step * i as f64, t1 + step * (i + 1) as f64);
        let (pa, pb, da, db) = (at(a), at(b), deriv(a), deriv(b));
        let end = if i + 1 == n { p1 } else { pb };
        out.push([[pa[0] + k * da[0], pa[1] + k * da[1]], [pb[0] - k * db[0], pb[1] - k * db[1]], end]);
    }
    out
}

/// A path's `d` as subpaths (absolute and relative `M L H V C S Q T A Z`).
/// Reading stops at the first bad token and keeps what came before.
pub fn parse_path_data(d: &str) -> Vec<Subpath> {
    let mut lx = Lexer::new(d);
    let mut b = SubBuilder::default();
    let (mut cur, mut start) = ([0.0f64, 0.0], [0.0f64, 0.0]);
    // The last cubic / quadratic control, for S and T.
    let (mut last_c, mut last_q): (Option<[f64; 2]>, Option<[f64; 2]>) = (None, None);
    let mut cmd: Option<u8> = None;
    loop {
        let c = match lx.command() {
            Some(c) => c,
            None => match cmd {
                // Numbers repeat the last command (after M, as a line).
                Some(c) if !matches!(c, b'Z' | b'z') => {
                    let save = lx.i;
                    if lx.number().is_none() {
                        break;
                    }
                    lx.i = save;
                    match c {
                        b'M' => b'L',
                        b'm' => b'l',
                        c => c,
                    }
                }
                _ => break,
            },
        };
        let rel = c.is_ascii_lowercase();
        let off = |p: [f64; 2], cur: [f64; 2]| if rel { [p[0] + cur[0], p[1] + cur[1]] } else { p };
        let ok = match c.to_ascii_uppercase() {
            b'M' => lx.numbers::<2>().map(|v| {
                cur = off(v, cur);
                start = cur;
                b.move_to(cur);
                (None, None)
            }),
            b'L' => lx.numbers::<2>().map(|v| {
                let p = off(v, cur);
                b.line_to(cur, p);
                cur = p;
                (None, None)
            }),
            b'H' => lx.number().map(|v| {
                let p = [if rel { cur[0] + v } else { v }, cur[1]];
                b.line_to(cur, p);
                cur = p;
                (None, None)
            }),
            b'V' => lx.number().map(|v| {
                let p = [cur[0], if rel { cur[1] + v } else { v }];
                b.line_to(cur, p);
                cur = p;
                (None, None)
            }),
            b'C' => lx.numbers::<6>().map(|v| {
                let (c1, c2, p) = (off([v[0], v[1]], cur), off([v[2], v[3]], cur), off([v[4], v[5]], cur));
                b.cubic_to(cur, c1, c2, p);
                cur = p;
                (Some(c2), None)
            }),
            b'S' => lx.numbers::<4>().map(|v| {
                let c1 = last_c.map_or(cur, |l| [2.0 * cur[0] - l[0], 2.0 * cur[1] - l[1]]);
                let (c2, p) = (off([v[0], v[1]], cur), off([v[2], v[3]], cur));
                b.cubic_to(cur, c1, c2, p);
                cur = p;
                (Some(c2), None)
            }),
            b'Q' | b'T' => {
                let q = if c.eq_ignore_ascii_case(&b'Q') {
                    lx.numbers::<4>().map(|v| (off([v[0], v[1]], cur), off([v[2], v[3]], cur)))
                } else {
                    lx.numbers::<2>().map(|v| (last_q.map_or(cur, |l| [2.0 * cur[0] - l[0], 2.0 * cur[1] - l[1]]), off(v, cur)))
                };
                q.map(|(q, p)| {
                    let c1 = [cur[0] + 2.0 / 3.0 * (q[0] - cur[0]), cur[1] + 2.0 / 3.0 * (q[1] - cur[1])];
                    let c2 = [p[0] + 2.0 / 3.0 * (q[0] - p[0]), p[1] + 2.0 / 3.0 * (q[1] - p[1])];
                    b.cubic_to(cur, c1, c2, p);
                    cur = p;
                    (None, Some(q))
                })
            }
            b'A' => (|| {
                let [rx, ry, phi] = lx.numbers::<3>()?;
                let large = lx.flag()?;
                let sweep = lx.flag()?;
                let p = off(lx.numbers::<2>()?, cur);
                for [c1, c2, e] in arc_to_cubics(cur, rx, ry, phi, large, sweep, p) {
                    if (rx.abs() < 1e-12 || ry.abs() < 1e-12) && c1 == cur {
                        b.line_to(cur, e);
                    } else {
                        b.cubic_to(cur, c1, c2, e);
                    }
                    cur = e;
                }
                cur = p;
                Some((None, None))
            })(),
            b'Z' => {
                b.finish(true);
                cur = start;
                Some((None, None))
            }
            _ => None,
        };
        let Some((lc, lq)) = ok else { break };
        (last_c, last_q) = (lc, lq);
        cmd = Some(c);
    }
    b.finish(false);
    b.done
}

// ── Transforms, colours, lengths ────────────────────────────────────────

/// A `transform` list; the rightmost applies first.
pub fn parse_transform(s: &str) -> Affine {
    let mut m = Affine::default();
    let mut rest = s;
    while let Some(open) = rest.find('(') {
        let name = rest[..open].trim_matches(|c: char| c.is_whitespace() || c == ',');
        let Some(close) = rest[open..].find(')') else { break };
        let mut lx = Lexer::new(&rest[open + 1..open + close]);
        let mut a = Vec::new();
        while let Some(v) = lx.number() {
            a.push(v);
        }
        let g = |i: usize, d: f64| a.get(i).copied().unwrap_or(d);
        let t = match name {
            "matrix" if a.len() == 6 => Affine { a: a[0], b: a[1], c: a[2], d: a[3], e: a[4], f: a[5] },
            "translate" if !a.is_empty() => Affine { e: a[0], f: g(1, 0.0), ..Affine::default() },
            "scale" if !a.is_empty() => Affine { a: a[0], d: g(1, a[0]), ..Affine::default() },
            "rotate" if !a.is_empty() => {
                let r = a[0].to_radians();
                let rot = Affine { a: r.cos(), b: r.sin(), c: -r.sin(), d: r.cos(), e: 0.0, f: 0.0 };
                let (cx, cy) = (g(1, 0.0), g(2, 0.0));
                Affine { e: cx, f: cy, ..Affine::default() }.then_after(&rot.then_after(&Affine { e: -cx, f: -cy, ..Affine::default() }))
            }
            "skewX" if !a.is_empty() => Affine { c: a[0].to_radians().tan(), ..Affine::default() },
            "skewY" if !a.is_empty() => Affine { b: a[0].to_radians().tan(), ..Affine::default() },
            _ => Affine::default(),
        };
        m = m.then_after(&t);
        rest = &rest[open + close + 1..];
    }
    m
}

/// A fill or stroke paint.
#[derive(Clone, Debug, PartialEq)]
pub enum Paint {
    None,
    Color([f32; 3]),
    /// A gradient (or pattern) reference, with its fallback colour.
    Url {
        id: String,
        fallback: Option<[f32; 3]>,
    },
}

const NAMED: [(&str, [u8; 3]); 22] = [
    ("black", [0, 0, 0]),
    ("white", [255, 255, 255]),
    ("red", [255, 0, 0]),
    ("green", [0, 128, 0]),
    ("blue", [0, 0, 255]),
    ("yellow", [255, 255, 0]),
    ("cyan", [0, 255, 255]),
    ("magenta", [255, 0, 255]),
    ("gray", [128, 128, 128]),
    ("grey", [128, 128, 128]),
    ("silver", [192, 192, 192]),
    ("maroon", [128, 0, 0]),
    ("olive", [128, 128, 0]),
    ("lime", [0, 255, 0]),
    ("aqua", [0, 255, 255]),
    ("teal", [0, 128, 128]),
    ("navy", [0, 0, 128]),
    ("fuchsia", [255, 0, 255]),
    ("purple", [128, 0, 128]),
    ("orange", [255, 165, 0]),
    ("pink", [255, 192, 203]),
    ("brown", [165, 42, 42]),
];

/// A colour: `#rgb`, `#rrggbb`, `rgb()`/`rgba()` (numbers or %), a named
/// colour, or `currentColor` (black). `None` when it doesn't read.
pub fn parse_color(s: &str) -> Option<[f32; 3]> {
    let s = s.trim();
    let byte = |v: u8| f32::from(v) / 255.0;
    if let Some(h) = s.strip_prefix('#') {
        let v: Vec<u8> = h.chars().map(|c| c.to_digit(16).map(|d| d as u8)).collect::<Option<_>>()?;
        return match v.len() {
            3 => Some([byte(v[0] * 17), byte(v[1] * 17), byte(v[2] * 17)]),
            6 => Some([byte(v[0] * 16 + v[1]), byte(v[2] * 16 + v[3]), byte(v[4] * 16 + v[5])]),
            _ => None,
        };
    }
    let low = s.to_ascii_lowercase();
    if let Some(args) = low.strip_prefix("rgba(").or_else(|| low.strip_prefix("rgb(")).and_then(|a| a.strip_suffix(')')) {
        let parts: Vec<&str> = args.split(|c: char| c == ',' || c == '/' || c.is_whitespace()).filter(|p| !p.is_empty()).collect();
        if parts.len() < 3 {
            return None;
        }
        let ch = |p: &str| -> Option<f32> {
            Some(
                match p.strip_suffix('%') {
                    Some(n) => n.parse::<f32>().ok()? / 100.0,
                    None => p.parse::<f32>().ok()? / 255.0,
                }
                .clamp(0.0, 1.0),
            )
        };
        return Some([ch(parts[0])?, ch(parts[1])?, ch(parts[2])?]);
    }
    if low == "currentcolor" {
        return Some([0.0, 0.0, 0.0]);
    }
    NAMED.iter().find(|(n, _)| *n == low).map(|(_, c)| [byte(c[0]), byte(c[1]), byte(c[2])])
}

/// A paint: `none`/`transparent`, a colour, or `url(#id) [fallback]`.
/// `None` when it doesn't read (the inherited paint stays).
pub fn parse_paint(s: &str) -> Option<Paint> {
    let s = s.trim();
    if s == "none" || s == "transparent" {
        return Some(Paint::None);
    }
    if let Some(rest) = s.strip_prefix("url(") {
        let close = rest.find(')')?;
        let id = rest[..close].trim().trim_matches(|c| c == '\'' || c == '"').trim_start_matches('#').to_string();
        let fallback = parse_color(&rest[close + 1..]);
        return Some(Paint::Url { id, fallback });
    }
    parse_color(s).map(Paint::Color)
}

/// A length in user units; percentages read against `of`.
fn length(s: &str, of: f64) -> Option<f64> {
    let s = s.trim();
    if let Some(p) = s.strip_suffix('%') {
        return p.trim().parse::<f64>().ok().map(|v| v / 100.0 * of);
    }
    let s = s.strip_suffix("px").unwrap_or(s);
    s.trim().parse().ok()
}

/// The root's viewBox mapping (`meet`, centred) and the drawing's size.
/// Width and height count only as bare numbers or px.
pub fn root_map(view_box: Option<[f64; 4]>, width: Option<f64>, height: Option<f64>) -> (Affine, f64, f64) {
    let Some(vb) = view_box.filter(|v| v[2] > 0.0 && v[3] > 0.0) else {
        return (Affine::default(), width.unwrap_or(0.0), height.unwrap_or(0.0));
    };
    let (w, h) = match (width, height) {
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) => (w, w * vb[3] / vb[2]),
        (None, Some(h)) => (h * vb[2] / vb[3], h),
        (None, None) => (vb[2], vb[3]),
    };
    let s = (w / vb[2]).min(h / vb[3]);
    let e = -vb[0] * s + (w - vb[2] * s) / 2.0;
    let f = -vb[1] * s + (h - vb[3] * s) / 2.0;
    (Affine { a: s, b: 0.0, c: 0.0, d: s, e, f }, w, h)
}

fn dimension(s: Option<&str>) -> Option<f64> {
    let s = s?.trim();
    let n = s.strip_suffix("px").unwrap_or(s);
    n.trim().parse().ok().filter(|v: &f64| *v > 0.0)
}

// ── Styles ──────────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
struct Style {
    fill: Paint,
    stroke: Paint,
    stroke_width: f64,
    fill_opacity: f32,
    stroke_opacity: f32,
    miter: f64,
    cap: LineCap,
    join: LineJoin,
    dash: Option<Vec<f64>>,
    nonzero: bool,
    hidden: bool,
    /// Ids of `marker-start` / `marker-end`.
    markers: [Option<String>; 2],
}

impl Default for Style {
    fn default() -> Self {
        Self {
            fill: Paint::Color([0.0, 0.0, 0.0]),
            stroke: Paint::None,
            stroke_width: 1.0,
            fill_opacity: 1.0,
            stroke_opacity: 1.0,
            miter: 4.0,
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            dash: None,
            nonzero: true,
            hidden: false,
            markers: [None, None],
        }
    }
}

/// An element's own properties: presentation attributes, then `style=""`.
fn props<'a>(n: Node<'a, '_>) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for a in n.attributes() {
        if a.namespace().is_none() {
            out.insert(a.name().to_string(), a.value().to_string());
        }
    }
    if let Some(st) = n.attribute("style") {
        for decl in st.split(';') {
            if let Some((k, v)) = decl.split_once(':') {
                let v = v.trim().trim_end_matches("!important").trim();
                out.insert(k.trim().to_string(), v.to_string());
            }
        }
    }
    out
}

fn unit64(v: &str) -> Option<f64> {
    let v = v.trim();
    let x = match v.strip_suffix('%') {
        Some(p) => p.trim().parse::<f64>().ok()? / 100.0,
        None => v.parse::<f64>().ok()?,
    };
    Some(x.clamp(0.0, 1.0))
}

fn unit(v: &str) -> Option<f32> {
    let v = v.trim();
    let x = match v.strip_suffix('%') {
        Some(p) => p.parse::<f32>().ok()? / 100.0,
        None => v.parse::<f32>().ok()?,
    };
    Some(x.clamp(0.0, 1.0))
}

/// `parent`'s style with `p` applied; also the element's own opacity and
/// whether `display:none` drops it.
fn cascade(parent: &Style, p: &HashMap<String, String>) -> (Style, f32, bool) {
    let mut s = parent.clone();
    let get = |k: &str| p.get(k).map(String::as_str).filter(|v| *v != "inherit");
    if let Some(v) = get("fill").and_then(parse_paint) {
        s.fill = v;
    }
    if let Some(v) = get("stroke").and_then(parse_paint) {
        s.stroke = v;
    }
    if let Some(v) = get("stroke-width").and_then(|v| length(v, 1.0)) {
        s.stroke_width = v.max(0.0);
    }
    if let Some(v) = get("fill-opacity").and_then(unit) {
        s.fill_opacity = v;
    }
    if let Some(v) = get("stroke-opacity").and_then(unit) {
        s.stroke_opacity = v;
    }
    if let Some(v) = get("stroke-miterlimit").and_then(|v| v.trim().parse::<f64>().ok()) {
        s.miter = v.max(1.0);
    }
    match get("stroke-linecap") {
        Some("round") => s.cap = LineCap::Round,
        Some("square") => s.cap = LineCap::Square,
        Some("butt") => s.cap = LineCap::Butt,
        _ => {}
    }
    match get("stroke-linejoin") {
        Some("round") => s.join = LineJoin::Round,
        Some("bevel") => s.join = LineJoin::Bevel,
        Some("miter" | "miter-clip" | "arcs") => s.join = LineJoin::Miter,
        _ => {}
    }
    if let Some(v) = get("stroke-dasharray") {
        s.dash = if v.trim() == "none" {
            None
        } else {
            let vals: Option<Vec<f64>> = v
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter(|t| !t.is_empty())
                .map(|t| length(t, 1.0).filter(|x| *x >= 0.0))
                .collect();
            match vals {
                Some(mut d) if !d.is_empty() && d.iter().any(|x| *x > 0.0) => {
                    if d.len() % 2 == 1 {
                        d.extend(d.clone());
                    }
                    Some(d)
                }
                _ => None,
            }
        };
    }
    match get("fill-rule") {
        Some("evenodd") => s.nonzero = false,
        Some("nonzero") => s.nonzero = true,
        _ => {}
    }
    // The `marker` shorthand sets both ends, then the longhands; `none`
    // clears an inherited one.
    if let Some(v) = get("marker") {
        s.markers = [url_id(v), url_id(v)];
    }
    for (k, name) in ["marker-start", "marker-end"].into_iter().enumerate() {
        if let Some(v) = get(name) {
            s.markers[k] = url_id(v);
        }
    }
    match get("visibility") {
        Some("hidden" | "collapse") => s.hidden = true,
        Some("visible") => s.hidden = false,
        _ => {}
    }
    let opacity = get("opacity").and_then(unit).unwrap_or(1.0);
    let display_none = p.get("display").is_some_and(|v| v.trim() == "none");
    (s, opacity, display_none)
}

// ── Shapes ──────────────────────────────────────────────────────────────

/// A basic shape as path data (`None` for a zero-size or unknown one).
pub fn shape_to_path_data(tag: &str, p: &HashMap<String, String>) -> Option<String> {
    let n = |k: &str| p.get(k).and_then(|v| length(v, 0.0)).unwrap_or(0.0);
    let f = |v: f64| crate::svg_export::fmt_num(v, 6);
    Some(match tag {
        "path" => p.get("d")?.clone(),
        "rect" => {
            let (x, y, w, h) = (n("x"), n("y"), n("width"), n("height"));
            if w <= 0.0 || h <= 0.0 {
                return None;
            }
            let (rx0, ry0) = (p.get("rx").and_then(|v| length(v, w)), p.get("ry").and_then(|v| length(v, h)));
            let (rx, ry) = match (rx0, ry0) {
                (Some(a), Some(b)) => (a, b),
                (Some(a), None) => (a, a),
                (None, Some(b)) => (b, b),
                (None, None) => (0.0, 0.0),
            };
            let (rx, ry) = (rx.clamp(0.0, w / 2.0), ry.clamp(0.0, h / 2.0));
            if rx <= 0.0 || ry <= 0.0 {
                format!("M{} {}H{}V{}H{}Z", f(x), f(y), f(x + w), f(y + h), f(x))
            } else {
                let a = format!("A{} {} 0 0 1", f(rx), f(ry));
                format!(
                    "M{} {}H{}{a} {} {}V{}{a} {} {}H{}{a} {} {}V{}{a} {} {}Z",
                    f(x + rx),
                    f(y),
                    f(x + w - rx),
                    f(x + w),
                    f(y + ry),
                    f(y + h - ry),
                    f(x + w - rx),
                    f(y + h),
                    f(x + rx),
                    f(x),
                    f(y + h - ry),
                    f(y + ry),
                    f(x + rx),
                    f(y)
                )
            }
        }
        "circle" | "ellipse" => {
            let (cx, cy) = (n("cx"), n("cy"));
            let (rx, ry) = if tag == "circle" { (n("r"), n("r")) } else { (n("rx"), n("ry")) };
            if rx <= 0.0 || ry <= 0.0 {
                return None;
            }
            let a = format!("A{} {} 0 0 1", f(rx), f(ry));
            format!(
                "M{} {}{a} {} {}{a} {} {}{a} {} {}{a} {} {}Z",
                f(cx + rx),
                f(cy),
                f(cx),
                f(cy + ry),
                f(cx - rx),
                f(cy),
                f(cx),
                f(cy - ry),
                f(cx + rx),
                f(cy)
            )
        }
        "line" => format!("M{} {}L{} {}", f(n("x1")), f(n("y1")), f(n("x2")), f(n("y2"))),
        "polyline" | "polygon" => {
            let mut lx = Lexer::new(p.get("points")?);
            let mut pts = Vec::new();
            while let Some(v) = lx.numbers::<2>() {
                pts.push(v);
            }
            let first = pts.first()?;
            let mut d = format!("M{} {}", f(first[0]), f(first[1]));
            for q in &pts[1..] {
                d.push_str(&format!("L{} {}", f(q[0]), f(q[1])));
            }
            if tag == "polygon" {
                d.push('Z');
            }
            d
        }
        _ => return None,
    })
}

// ── Gradients ───────────────────────────────────────────────────────────

/// A gradient element's attributes and stops, following `href` (up to 8).
fn gradient_chain<'a, 'i>(
    doc: &'a Document<'i>,
    ids: &HashMap<String, Node<'a, 'i>>,
    id: &str,
) -> Option<(Node<'a, 'i>, Vec<Node<'a, 'i>>)> {
    let _ = doc;
    let first = *ids.get(id)?;
    let tag = first.tag_name().name();
    if tag != "linearGradient" && tag != "radialGradient" {
        return None;
    }
    let mut chain = vec![first];
    let mut cur = first;
    for _ in 0..8 {
        let href = cur.attribute("href").or_else(|| cur.attribute(("http://www.w3.org/1999/xlink", "href")));
        let Some(next) = href.and_then(|h| h.strip_prefix('#')).and_then(|h| ids.get(h)) else { break };
        if chain.iter().any(|c| c == next) {
            break;
        }
        chain.push(*next);
        cur = *next;
    }
    Some((first, chain))
}

fn chain_attr<'a>(chain: &[Node<'a, '_>], name: &str) -> Option<&'a str> {
    chain.iter().find_map(|n| n.attribute(name))
}

/// A gradient paint as a document-space gradient for a shape with local
/// box `bbox`, drawn through `m`.
fn gradient_from_svg<'a, 'i>(
    doc: &'a Document<'i>,
    ids: &HashMap<String, Node<'a, 'i>>,
    id: &str,
    bbox: Option<[f64; 4]>,
    m: &Affine,
) -> Option<Gradient> {
    let (first, chain) = gradient_chain(doc, ids, id)?;
    let stops_node = chain.iter().find(|n| n.children().any(|c| c.has_tag_name("stop")))?;
    let mut stops = Vec::new();
    let mut last = 0.0f64;
    for st in stops_node.children().filter(|c| c.has_tag_name("stop")) {
        let p = props(st);
        let off = p.get("offset").and_then(|v| unit64(v)).unwrap_or(0.0).max(last);
        last = off;
        let color = p.get("stop-color").and_then(|v| parse_color(v)).unwrap_or([0.0, 0.0, 0.0]);
        let opacity = p.get("stop-opacity").and_then(|v| unit(v)).unwrap_or(1.0);
        stops.push(GradientStop { offset: off, color, opacity, ..Default::default() });
    }
    if stops.is_empty() {
        return None;
    }
    let user = chain_attr(&chain, "gradientUnits") == Some("userSpaceOnUse");
    let bbox = if user { None } else { Some(bbox?) };
    let len = |name: &str, def: &str| {
        let v = chain_attr(&chain, name).unwrap_or(def);
        // In box units a percentage is a fraction of the box; user-space
        // percentages read the same way (of 1).
        length(v, 1.0).unwrap_or(0.0)
    };
    let kind = if first.has_tag_name("radialGradient") { GradientKind::Radial } else { GradientKind::Linear };
    let (base, focal) = match kind {
        GradientKind::Linear => {
            let (x1, y1, x2, y2) = (len("x1", "0%"), len("y1", "0%"), len("x2", "100%"), len("y2", "0%"));
            let (dx, dy) = (x2 - x1, y2 - y1);
            (Affine { a: dx, b: dy, c: -dy, d: dx, e: x1, f: y1 }, None)
        }
        GradientKind::Radial => {
            let (cx, cy, r) = (len("cx", "50%"), len("cy", "50%"), len("r", "50%"));
            if r <= 0.0 {
                return None;
            }
            let fx = chain_attr(&chain, "fx").map(|_| len("fx", "50%"));
            let fy = chain_attr(&chain, "fy").map(|_| len("fy", "50%"));
            let focal = (fx.is_some() || fy.is_some()).then(|| XY { x: (fx.unwrap_or(cx) - cx) / r, y: (fy.unwrap_or(cy) - cy) / r });
            (Affine { a: r, b: 0.0, c: 0.0, d: r, e: cx, f: cy }, focal.filter(|f| f.x != 0.0 || f.y != 0.0))
        }
    };
    let gt = chain_attr(&chain, "gradientTransform").map(parse_transform).unwrap_or_default();
    let boxm = bbox.map_or(Affine::default(), |b| Affine { a: b[2], b: 0.0, c: 0.0, d: b[3], e: b[0], f: b[1] });
    let transform = m.then_after(&boxm.then_after(&gt.then_after(&base)));
    let spread = match chain_attr(&chain, "spreadMethod") {
        Some("reflect") => Some(Spread::Reflect),
        Some("repeat") => Some(Spread::Repeat),
        _ => None,
    };
    Some(Gradient { kind, transform, stops, focal, spread, extra: Default::default() })
}

// ── The walk ────────────────────────────────────────────────────────────

/// A shape or a group, bottom first.
enum Item {
    Shape(Box<PathSpec>),
    Group { name: String, clip: bool, children: Vec<Item> },
}

/// Elements never drawn directly.
const SKIP: [&str; 17] = [
    "defs",
    "clipPath",
    "mask",
    "pattern",
    "linearGradient",
    "radialGradient",
    "filter",
    "symbol",
    "marker",
    "style",
    "script",
    "title",
    "desc",
    "metadata",
    "text",
    "image",
    "foreignObject",
];

struct Walk<'a, 'i, 'f> {
    doc: &'a Document<'i>,
    ids: HashMap<String, Node<'a, 'i>>,
    fresh: &'f mut dyn FnMut() -> String,
    skipped: usize,
    groups: usize,
    clips: usize,
    /// Symbol element id → (symbol id, name).
    symbols: HashMap<String, (String, String)>,
    /// `<use>` targets being expanded (cycle guard).
    stack: Vec<String>,
}

#[derive(Clone)]
struct Ctx {
    m: Affine,
    style: Style,
    opacity: f32,
    /// Inside a `<use>` of a `<symbol>`: its link (instance fresh per use).
    symbol: Option<SymbolLink>,
}

impl<'a, 'i> Walk<'a, 'i, '_> {
    fn children(&mut self, n: Node<'a, 'i>, cx: &Ctx) -> Vec<Item> {
        self.children_counted(n, cx).0
    }

    /// The items, and how many child elements drew anything.
    fn children_counted(&mut self, n: Node<'a, 'i>, cx: &Ctx) -> (Vec<Item>, usize) {
        let (mut out, mut drawn) = (Vec::new(), 0);
        for c in n.children().filter(Node::is_element) {
            let items = self.element(c, cx);
            drawn += usize::from(!items.is_empty());
            out.extend(items);
        }
        (out, drawn)
    }

    /// One element's items (several when it is flattened).
    fn element(&mut self, n: Node<'a, 'i>, cx: &Ctx) -> Vec<Item> {
        let tag = n.tag_name().name();
        if SKIP.contains(&tag) {
            if matches!(tag, "text" | "image") {
                self.skipped += 1;
            }
            return Vec::new();
        }
        let p = props(n);
        let (style, own_opacity, display_none) = cascade(&cx.style, &p);
        if display_none {
            return Vec::new();
        }
        let m = cx.m.then_after(&p.get("transform").map(|t| parse_transform(t)).unwrap_or_default());
        let mut inner = Ctx { m, style, opacity: cx.opacity * own_opacity, symbol: cx.symbol.clone() };
        let items = match tag {
            "g" | "svg" | "a" | "switch" => {
                let (kids, drawn) = self.children_counted(n, &inner);
                let layer = n.attribute(("http://www.inkscape.org/namespaces/inkscape", "groupmode")) == Some("layer");
                if tag == "g" && !layer && drawn >= 2 {
                    self.groups += 1;
                    let name = label(n).unwrap_or_else(|| format!("Group {}", self.groups));
                    vec![Item::Group { name, clip: false, children: kids }]
                } else {
                    kids
                }
            }
            "use" => self.use_element(n, &p, &mut inner),
            _ => self.shape(n, tag, &p, &inner).into_iter().map(|s| Item::Shape(Box::new(s))).collect(),
        };
        if items.is_empty() {
            return items;
        }
        match p
            .get("clip-path")
            .and_then(|v| url_id(v))
            .and_then(|id| self.clip_shape(&id, &cx.m.then_after(&p.get("transform").map(|t| parse_transform(t)).unwrap_or_default())))
        {
            Some(clip) => {
                self.clips += 1;
                let mut children = items;
                children.push(Item::Shape(Box::new(clip)));
                vec![Item::Group { name: format!("Clip Group {}", self.clips), clip: true, children }]
            }
            None => items,
        }
    }

    fn use_element(&mut self, n: Node<'a, 'i>, p: &HashMap<String, String>, cx: &mut Ctx) -> Vec<Item> {
        let href = n.attribute("href").or_else(|| n.attribute(("http://www.w3.org/1999/xlink", "href")));
        let Some(id) = href.and_then(|h| h.strip_prefix('#')) else { return Vec::new() };
        let Some(target) = self.ids.get(id).copied() else { return Vec::new() };
        if self.stack.len() >= 16 || self.stack.iter().any(|s| s == id) {
            return Vec::new();
        }
        let (x, y) = (p.get("x").and_then(|v| length(v, 0.0)).unwrap_or(0.0), p.get("y").and_then(|v| length(v, 0.0)).unwrap_or(0.0));
        cx.m = cx.m.then_after(&Affine { e: x, f: y, ..Affine::default() });
        self.stack.push(id.to_string());
        let out = if target.has_tag_name("symbol") {
            let (sid, name) = match self.symbols.get(id) {
                Some(s) => s.clone(),
                None => {
                    let name: String = label(target).unwrap_or_else(|| "Symbol".into()).chars().take(60).collect();
                    let s = ((self.fresh)(), name);
                    self.symbols.insert(id.to_string(), s.clone());
                    s
                }
            };
            let (tst, top, tnone) = cascade(&cx.style, &props(target));
            if tnone {
                Vec::new()
            } else {
                let link = SymbolLink { id: sid, name, instance: (self.fresh)(), transform: cx.m };
                let inner = Ctx { m: cx.m, style: tst, opacity: cx.opacity * top, symbol: cx.symbol.clone().or(Some(link)) };
                self.children(target, &inner)
            }
        } else {
            self.element(target, cx)
        };
        self.stack.pop();
        out
    }

    /// A `<clipPath>`'s closed subpaths as one shape, in document space.
    fn clip_shape(&mut self, id: &str, m: &Affine) -> Option<PathSpec> {
        let cp = *self.ids.get(id)?;
        if !cp.has_tag_name("clipPath") {
            return None;
        }
        let base = m.then_after(&cp.attribute("transform").map(parse_transform).unwrap_or_default());
        let mut subs = Vec::new();
        let mut evenodd = false;
        for c in cp.children().filter(Node::is_element) {
            let p = props(c);
            let Some(d) = shape_to_path_data(c.tag_name().name(), &p) else { continue };
            if p.get("clip-rule").is_some_and(|v| v.trim() == "evenodd") {
                evenodd = true;
            }
            let cm = base.then_after(&p.get("transform").map(|t| parse_transform(t)).unwrap_or_default());
            let spec = PathSpec {
                subpaths: parse_path_data(&d).into_iter().filter(|s| s.closed || s.anchors.len() >= 3).collect(),
                ..Default::default()
            };
            subs.extend(affine(&spec, &cm).subpaths.into_iter().map(|mut s| {
                s.closed = true;
                s
            }));
        }
        if subs.is_empty() {
            return None;
        }
        Some(PathSpec {
            subpaths: subs,
            fill: Some(PathFill { color: [0.0, 0.0, 0.0], opacity: 1.0, ..Default::default() }),
            fill_rule: (!evenodd).then_some(FillRule::Nonzero),
            id: Some((self.fresh)()),
            ..Default::default()
        })
    }

    fn paint(&self, paint: &Paint, bbox: Option<[f64; 4]>, m: &Affine) -> Option<([f32; 3], Option<Gradient>)> {
        match paint {
            Paint::None => None,
            Paint::Color(c) => Some((*c, None)),
            Paint::Url { id, fallback } => match gradient_from_svg(self.doc, &self.ids, id, bbox, m) {
                Some(g) => Some((g.stops[0].color, Some(g))),
                // A pattern or a missing gradient: the fallback, else black.
                None => Some((fallback.unwrap_or([0.0, 0.0, 0.0]), None)),
            },
        }
    }

    fn shape(&mut self, _n: Node<'a, 'i>, tag: &str, p: &HashMap<String, String>, cx: &Ctx) -> Vec<PathSpec> {
        if cx.style.hidden {
            return Vec::new();
        }
        let Some(d) = shape_to_path_data(tag, p) else { return Vec::new() };
        let subpaths = parse_path_data(&d);
        if subpaths.is_empty() {
            return Vec::new();
        }
        let local = PathSpec { subpaths: subpaths.clone(), ..Default::default() };
        let bbox = geometry_box([&local]);
        let st = &cx.style;
        // Gradients are mapped by `affine` along with the shape: aim them in local space.
        let fill = self.paint(&st.fill, bbox, &Affine::default()).map(|(color, gradient)| PathFill {
            color,
            opacity: st.fill_opacity * cx.opacity,
            gradient,
            ..Default::default()
        });
        let fill = fill.filter(|f| f.opacity > 0.0);
        let stroke = self.paint(&st.stroke, bbox, &Affine::default()).filter(|_| st.stroke_width > 0.0).map(|(color, _)| PathStroke {
            kind: Some(StrokeKind::Plain),
            brush_id: "hard-round".into(),
            size: st.stroke_width,
            color,
            opacity: st.stroke_opacity * cx.opacity,
            cap: Some(st.cap),
            join: Some(st.join),
            miter_limit: Some(st.miter),
            dash: st.dash.clone(),
            ..Default::default()
        });
        let mut stroke = stroke.filter(|s| s.opacity > 0.0);
        // Markers on an open line become its arrowheads.
        if let Some(s) = stroke.as_mut().filter(|_| subpaths.iter().any(|s| !s.closed)) {
            let head = |k: usize| {
                let marker = st.markers[k].as_ref().and_then(|id| self.ids.get(id)).filter(|n| n.has_tag_name("marker"))?;
                head_from_marker(*marker, st.stroke_width, k == 0)
            };
            (s.start_head, s.end_head) = (head(0), head(1));
        }
        let fill_rule = st.nonzero.then_some(FillRule::Nonzero);
        let open = subpaths.iter().any(|s| !s.closed);
        let mut out = Vec::new();
        match (fill, stroke) {
            (None, None) => return Vec::new(),
            (Some(f), s) if open => {
                let closed: Vec<Subpath> =
                    subpaths.iter().filter(|s| s.anchors.len() >= 3).map(|s| Subpath { closed: true, ..s.clone() }).collect();
                if !closed.is_empty() {
                    out.push(PathSpec { subpaths: closed, fill: Some(f), fill_rule, ..Default::default() });
                }
                if let Some(s) = s {
                    out.push(PathSpec { subpaths, stroke: Some(s), ..Default::default() });
                }
            }
            (f, s) => out.push(PathSpec { subpaths, fill: f, stroke: s, fill_rule, ..Default::default() }),
        }
        out.into_iter()
            .map(|s| {
                let mut s = affine(&s, &cx.m);
                // `affine` scales a stroke by the transform's area factor already.
                s.symbol = cx.symbol.clone();
                s.id = Some((self.fresh)());
                s
            })
            .collect()
    }
}

/// The arrowhead nearest an SVG `<marker>`, read from its first shape: a
/// circle is a Dot (filled) or Circle, a closed three-point shape a Triangle,
/// an open V an Arrow, four points a Diamond (or a notched Triangle), a line
/// or thin box a Bar. A start marker with `orient="auto"` lies along the
/// line, so a pointed one points back into it: flipped.
fn head_from_marker(marker: Node<'_, '_>, stroke_width: f64, at_start: bool) -> Option<ArrowHead> {
    use ArrowHeadKind as K;
    let mut kind = None;
    for el in marker.descendants().filter(Node::is_element) {
        let tag = el.tag_name().name();
        let p = props(el);
        let (st, _, none) = cascade(&Style::default(), &p);
        if st.hidden || none || !matches!(tag, "path" | "polygon" | "polyline" | "circle" | "ellipse" | "rect" | "line") {
            continue;
        }
        let filled = st.fill != Paint::None;
        let round = if filled { K::Dot } else { K::Circle };
        kind = Some(match tag {
            "circle" | "ellipse" => round,
            "line" => K::Bar,
            "rect" => {
                let side = |k: &str| p.get(k).and_then(|v| length(v, 0.0)).unwrap_or(0.0);
                let (w, h) = (side("width"), side("height"));
                if w.min(h) <= w.max(h) * 0.5 { K::Bar } else { K::Diamond }
            }
            _ => {
                let subs = shape_to_path_data(tag, &p).map(|d| parse_path_data(&d)).unwrap_or_default();
                let Some(sub) = subs.iter().find(|s| s.anchors.len() >= 2) else { continue };
                let mut pts: Vec<[f64; 2]> = sub.anchors.iter().map(|a| [a.x, a.y]).collect();
                // A closing point on the first one is not another corner.
                let (a, z) = (pts[0], pts[pts.len() - 1]);
                if pts.len() > 2 && (a[0] - z[0]).hypot(a[1] - z[1]) < 1e-6 {
                    pts.pop();
                }
                let curved = sub.anchors.iter().any(|a| a.in_handle() != [0.0; 2] || a.out_handle() != [0.0; 2]);
                match pts.len() {
                    _ if curved => round,
                    2 => K::Bar,
                    3 if filled && (sub.closed || tag == "polygon") => K::Triangle,
                    3 => K::Arrow,
                    4 if !notched(&pts) => K::Diamond,
                    _ => K::Triangle,
                }
            }
        });
        break;
    }
    let mut head = ArrowHead::new(kind?);
    // markerWidth is in stroke widths by default; a head is 4 units long, a
    // unit being the width (at least 2 px).
    let mw = marker.attribute("markerWidth").and_then(|v| length(v, 0.0)).filter(|v| *v > 0.0).unwrap_or(3.0);
    let px = if marker.attribute("markerUnits") == Some("userSpaceOnUse") { mw } else { mw * stroke_width };
    let k = (px / (4.0 * stroke_width.max(2.0))).clamp(HEAD_SCALE_MIN, HEAD_SCALE_MAX);
    let k = (k * 100.0).round() / 100.0;
    head.scale = ((k - 1.0).abs() > 0.05).then_some(k);
    head.flip = (at_start && marker.attribute("orient") == Some("auto") && head.kind.flips()).then_some(true);
    Some(head)
}

/// Is one of four points inside the triangle of the others?
fn notched(pts: &[[f64; 2]]) -> bool {
    pts.iter().enumerate().any(|(i, p)| {
        let t: Vec<[f64; 2]> = pts.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, q)| *q).collect();
        let side = |u: [f64; 2], v: [f64; 2]| (v[0] - u[0]) * (p[1] - u[1]) - (v[1] - u[1]) * (p[0] - u[0]);
        let s = [side(t[0], t[1]), side(t[1], t[2]), side(t[2], t[0])];
        s.iter().all(|v| *v > 0.0) || s.iter().all(|v| *v < 0.0)
    })
}

fn label(n: Node<'_, '_>) -> Option<String> {
    n.attribute(("http://www.inkscape.org/namespaces/inkscape", "label"))
        .or_else(|| n.attribute("id"))
        .map(str::to_string)
        .filter(|s| !s.is_empty())
}

fn url_id(v: &str) -> Option<String> {
    match parse_paint(v)? {
        Paint::Url { id, .. } => Some(id),
        _ => None,
    }
}

/// Flatten items to specs (bottom first) and the shape tree.
fn flatten(items: Vec<Item>, fresh: &mut dyn FnMut() -> String, specs: &mut Vec<PathSpec>) -> (Vec<VectorNode>, bool) {
    let mut nodes = Vec::new();
    let mut any = false;
    for it in items {
        match it {
            Item::Shape(s) => {
                nodes.push(VectorNode::Shape { id: s.id.clone().unwrap_or_default() });
                specs.push(*s);
            }
            Item::Group { name, clip, children } => {
                any = true;
                let (kids, _) = flatten(children, fresh, specs);
                nodes.push(VectorNode::Group { group: Group { id: fresh(), name, clip, ..Default::default() }, children: kids });
            }
        }
    }
    (nodes, any)
}

/// Read an SVG drawing. `fresh` makes unique ids (shapes, groups,
/// symbols, symbol copies).
pub fn import_svg(text: &str, fresh: &mut dyn FnMut() -> String) -> Result<SvgImport, SvgImportError> {
    let opts = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let doc = Document::parse_with_options(text, opts).map_err(|_| SvgImportError::NotSvg)?;
    let root = doc.root_element();
    if !root.has_tag_name("svg") {
        return Err(SvgImportError::NotSvg);
    }
    let ids: HashMap<String, Node> = doc.descendants().filter_map(|n| n.attribute("id").map(|id| (id.to_string(), n))).collect();
    let vb = root.attribute("viewBox").and_then(|v| {
        let mut lx = Lexer::new(v);
        lx.numbers::<4>()
    });
    let (m, mut w, mut h) = root_map(vb, dimension(root.attribute("width")), dimension(root.attribute("height")));
    let mut walk = Walk { doc: &doc, ids, fresh, skipped: 0, groups: 0, clips: 0, symbols: HashMap::new(), stack: Vec::new() };
    let p = props(root);
    let (style, opacity, _) = cascade(&Style::default(), &p);
    let cx = Ctx { m, style, opacity, symbol: None };
    let items = walk.children(root, &cx);
    let skipped = walk.skipped;
    let mut specs = Vec::new();
    let (nodes, grouped) = flatten(items, walk.fresh, &mut specs);
    if (w <= 0.0 || h <= 0.0)
        && let Some(b) = geometry_box(&specs)
    {
        (w, h) = (b[0] + b[2], b[1] + b[3]);
    }
    Ok(SvgImport { specs, tree: grouped.then_some(nodes), width: w, height: h, skipped })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pts(s: &Subpath) -> Vec<[f64; 2]> {
        s.anchors.iter().map(|a| [a.x, a.y]).collect()
    }

    fn ids() -> impl FnMut() -> String {
        let mut n = 0;
        move || {
            n += 1;
            format!("id{n}")
        }
    }

    #[test]
    fn path_data_reads_lines_moves_and_numbers() {
        let s = parse_path_data("M10 10 L20 10 V20 H10 Z");
        assert_eq!(s.len(), 1);
        assert!(s[0].closed);
        assert_eq!(pts(&s[0]), [[10.0, 10.0], [20.0, 10.0], [20.0, 20.0], [10.0, 20.0]]);
        let s = parse_path_data("m10 10 10 0 0 10z");
        assert!(s[0].closed);
        assert_eq!(pts(&s[0]), [[10.0, 10.0], [20.0, 10.0], [20.0, 20.0]]);
        let s = parse_path_data("M0 0L10 10 M50 50 L60 60");
        assert_eq!(s.len(), 2);
        assert!(!s[0].closed && !s[1].closed);
        assert_eq!(pts(&parse_path_data("M.5.5L-1-2")[0]), [[0.5, 0.5], [-1.0, -2.0]]);
        assert_eq!(pts(&parse_path_data("M0 0 L10 10 L oops")[0]).len(), 2);
        assert!(parse_path_data("").is_empty());
    }

    #[test]
    fn curves_keep_relative_handles_and_mark_smooth_points() {
        let s = parse_path_data("M0 0 C0 10 20 10 20 0 S40 -10 40 0");
        let a = &s[0].anchors;
        assert_eq!(a[0].out_y, Some(10.0));
        assert_eq!((a[1].in_x, a[1].in_y, a[1].out_x, a[1].out_y), (Some(0.0), Some(10.0), Some(0.0), Some(-10.0)));
        assert_eq!(a[1].kind, AnchorKind::Smooth);
        let q = parse_path_data("M0 0 Q30 30 60 0");
        let a = &q[0].anchors;
        assert!((a[0].out_x.unwrap() - 20.0).abs() < 1e-9 && (a[0].out_y.unwrap() - 20.0).abs() < 1e-9);
        assert!((a[1].in_x.unwrap() + 20.0).abs() < 1e-9);
    }

    #[test]
    fn arcs_become_cubics_on_the_circle() {
        let s = parse_path_data("M100 0 a100 100 0 01100 0");
        let last = s[0].anchors.last().unwrap();
        assert!((last.x - 200.0).abs() < 1e-9 && last.y.abs() < 1e-9);
        // Every sampled point is on the circle round (150, y) of radius 100? The radius
        // scales up to 50 here (the chord is 100): check against that.
        let s = parse_path_data("M0 0 A100 100 0 0 1 200 0");
        let spec = PathSpec { subpaths: s, ..Default::default() };
        for p in onepaint_stroke::bezier::flatten_subpath(&spec.subpaths[0], 0.5) {
            let r = (p[0] - 100.0).hypot(p[1]);
            assert!((r - 100.0).abs() < 0.03, "{p:?} at {r}");
        }
        let c = arc_to_cubics([0.0, 0.0], 1.0, 1.0, 0.0, false, true, [100.0, 0.0]);
        assert!((c.last().unwrap()[2][0] - 100.0).abs() < 1e-9);
        assert_eq!(arc_to_cubics([0.0, 0.0], 0.0, 5.0, 0.0, false, true, [10.0, 0.0]), vec![[[0.0, 0.0], [10.0, 0.0], [10.0, 0.0]]]);
    }

    #[test]
    fn transforms_compose_right_to_left() {
        let m = parse_transform("translate(100,0) scale(2)");
        assert_eq!(m.apply([5.0, 0.0]), [110.0, 0.0]);
        let r = parse_transform("rotate(90 10 10)").apply([20.0, 10.0]);
        assert!((r[0] - 10.0).abs() < 1e-9 && (r[1] - 20.0).abs() < 1e-9);
    }

    #[test]
    fn colours_and_paints_read() {
        assert_eq!(parse_color("#ff8000"), Some([1.0, 128.0 / 255.0, 0.0]));
        assert_eq!(parse_color("#0f0"), Some([0.0, 1.0, 0.0]));
        assert_eq!(parse_color("rgb(100%,0%,50%)"), Some([1.0, 0.0, 0.5]));
        assert_eq!(parse_color("Navy"), Some([0.0, 0.0, 128.0 / 255.0]));
        assert_eq!(parse_paint("none"), Some(Paint::None));
        assert_eq!(parse_color("url(#grad)"), None);
        assert_eq!(parse_paint("url('#sky') red"), Some(Paint::Url { id: "sky".into(), fallback: Some([1.0, 0.0, 0.0]) }));
    }

    fn props_of(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn basic_shapes_become_path_data() {
        assert_eq!(
            shape_to_path_data("rect", &props_of(&[("x", "1"), ("y", "2"), ("width", "10"), ("height", "5")])).unwrap(),
            "M1 2H11V7H1Z"
        );
        assert!(shape_to_path_data("rect", &props_of(&[("width", "10"), ("height", "5"), ("rx", "2")])).unwrap().contains("A2 2"));
        assert_eq!(shape_to_path_data("polygon", &props_of(&[("points", "0,0 10,0 5,8")])).unwrap(), "M0 0L10 0L5 8Z");
        assert!(shape_to_path_data("circle", &props_of(&[("r", "0")])).is_none());
    }

    #[test]
    fn the_view_box_maps_meet_and_centred() {
        let (m, w, h) = root_map(Some([0.0, 0.0, 100.0, 50.0]), Some(400.0), Some(400.0));
        assert_eq!((m.a, m.f, w, h), (4.0, 100.0, 400.0, 400.0));
        let (m, _, _) = root_map(Some([10.0, 10.0, 100.0, 100.0]), None, None);
        assert_eq!(m.e, -10.0);
    }

    #[test]
    fn styles_inherit_and_open_fills_split() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">
            <g fill="blue" style="fill:red" stroke-dasharray="5">
              <path d="M0 0 L10 0 L10 10" stroke="black"/>
            </g>
            <g opacity="0.5"><rect width="10" height="10" fill="url(#nope)"/></g>
            <path d="M0 0 L5 5 L0 5 Z" fill-rule="evenodd"/>
            <text>hi</text>
          </svg>"#;
        let r = import_svg(svg, &mut ids()).unwrap();
        assert_eq!(r.skipped, 1);
        assert_eq!(r.specs.len(), 4, "the open filled, stroked path is a fill and a stroke");
        let (f, s) = (&r.specs[0], &r.specs[1]);
        assert_eq!(f.fill.as_ref().unwrap().color, [1.0, 0.0, 0.0], "style wins over the attribute");
        assert!(f.subpaths[0].closed && f.stroke.is_none());
        assert_eq!(s.stroke.as_ref().unwrap().dash, Some(vec![5.0, 5.0]));
        assert!(s.fill.is_none() && !s.subpaths[0].closed);
        let rect = &r.specs[2];
        assert_eq!(rect.fill.as_ref().unwrap().color, [0.0, 0.0, 0.0], "a url() that doesn't resolve is black");
        assert_eq!(rect.fill.as_ref().unwrap().opacity, 0.5);
        assert_eq!(rect.fill_rule, Some(FillRule::Nonzero), "SVG's default rule");
        assert_eq!(r.specs[3].fill_rule, None, "even-odd is ours");
        assert!(r.tree.is_none());
        assert_eq!((r.width, r.height), (100.0, 100.0));
    }

    fn gradient_of(svg: &str) -> Gradient {
        let r = import_svg(svg, &mut ids()).unwrap();
        r.specs[0].fill.as_ref().unwrap().gradient.clone().unwrap()
    }

    fn t_at(g: &Gradient, p: [f64; 2]) -> [f64; 2] {
        crate::gradient::invert(&g.transform).unwrap().apply(p)
    }

    #[test]
    fn gradients_map_box_and_user_space() {
        let g = gradient_of(
            r#"<svg xmlns="http://www.w3.org/2000/svg"><defs><linearGradient id="g"><stop offset="0" stop-color="red"/><stop offset="40%" style="stop-color:#f00;stop-opacity:.5"/></linearGradient></defs>
            <rect x="100" y="0" width="200" height="50" fill="url(#g)"/></svg>"#,
        );
        assert!((t_at(&g, [100.0, 0.0])[0]).abs() < 1e-9);
        assert!((t_at(&g, [200.0, 25.0])[0] - 0.5).abs() < 1e-9);
        assert!((t_at(&g, [300.0, 10.0])[0] - 1.0).abs() < 1e-9);
        assert_eq!(g.stops[1].offset, 0.4);
        assert_eq!((g.stops[1].color, g.stops[1].opacity), ([1.0, 0.0, 0.0], 0.5));
        let g = gradient_of(
            r#"<svg xmlns="http://www.w3.org/2000/svg"><linearGradient id="g" gradientUnits="userSpaceOnUse" x1="0" x2="100" gradientTransform="translate(50)"><stop offset="0"/><stop offset="1"/></linearGradient>
            <rect width="300" height="10" fill="url(#g)"/></svg>"#,
        );
        assert!((t_at(&g, [100.0, 5.0])[0] - 0.5).abs() < 1e-9);
        let g = gradient_of(
            r#"<svg xmlns="http://www.w3.org/2000/svg"><radialGradient id="g" gradientUnits="userSpaceOnUse" cx="50" cy="50" r="50" fx="75" spreadMethod="reflect"><stop offset="0"/></radialGradient>
            <rect width="100" height="100" fill="url(#g)"/></svg>"#,
        );
        assert_eq!(g.focal, Some(XY { x: 0.5, y: 0.0 }));
        assert_eq!(g.spread, Some(Spread::Reflect));
        // A box radial fills the box as an ellipse.
        let g = gradient_of(
            r#"<svg xmlns="http://www.w3.org/2000/svg"><radialGradient id="g"><stop offset="0"/></radialGradient>
            <rect width="200" height="100" fill="url(#g)"/></svg>"#,
        );
        let e = t_at(&g, [200.0, 50.0]);
        assert!((e[0] - 1.0).abs() < 1e-9 && e[1].abs() < 1e-9);
        let e = t_at(&g, [100.0, 100.0]);
        assert!(e[0].abs() < 1e-9 && (e[1] - 1.0).abs() < 1e-9);
    }

    #[test]
    fn groups_clips_and_symbol_uses() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 100 100">
          <defs>
            <clipPath id="c"><rect width="50" height="50"/></clipPath>
            <symbol id="star"><rect width="5" height="5"/></symbol>
          </defs>
          <g id="Logo"><rect width="10" height="10"/><rect x="20" width="10" height="10"/></g>
          <g clip-path="url(#c)"><circle cx="10" cy="10" r="5"/></g>
          <use xlink:href="#star" x="60"/>
          <use href="#star" x="80" transform="scale(2)"/>
        </svg>"##;
        let r = import_svg(svg, &mut ids()).unwrap();
        let tree = r.tree.unwrap();
        let VectorNode::Group { group, children } = &tree[0] else { panic!() };
        assert_eq!((group.name.as_str(), children.len()), ("Logo", 2));
        let VectorNode::Group { group, children } = &tree[1] else { panic!() };
        assert!(group.clip && group.name == "Clip Group 1" && children.len() == 2);
        let uses: Vec<&PathSpec> = r.specs.iter().filter(|s| s.symbol.is_some()).collect();
        assert_eq!(uses.len(), 2);
        let (a, b) = (uses[0].symbol.as_ref().unwrap(), uses[1].symbol.as_ref().unwrap());
        assert_eq!((a.id.as_str(), a.name.as_str()), (b.id.as_str(), "star"));
        assert_ne!(a.instance, b.instance);
        assert_eq!((b.transform.a, b.transform.e), (2.0, 160.0));
        assert_eq!(uses[1].subpaths[0].anchors[0].x, 160.0);
        assert!(matches!(import_svg("<html/>", &mut ids()), Err(SvgImportError::NotSvg)));
        assert!(matches!(import_svg("not xml", &mut ids()), Err(SvgImportError::NotSvg)));
    }
}
