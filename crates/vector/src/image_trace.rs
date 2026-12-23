//! Image Trace (happypaint `engine/vector/image-trace.ts`, v0.249.0;
//! Illustrator's Image Trace + Expand, Inkscape's Trace Bitmap): a raster
//! layer's pixels → filled vector shapes.
//!
//! 1. Working size: images bigger than `max_pixels` are box-averaged down
//!    by a whole factor first (the shapes are scaled back up).
//! 2. Colours: median cut on a sample picks the palette; every pixel takes
//!    its nearest palette colour through a 15-bit lookup table. Pixels with
//!    alpha < 128 are never traced; with `ignore_white`, near-white palette
//!    colours are not either. Black and white: the darkness over white is
//!    the field, cut at `threshold`, so the outline sits between pixels
//!    where the anti-aliasing says it does.
//! 3. Stacked shapes: colours are ordered by area, largest at the bottom,
//!    and shape k covers every pixel of colour k or any colour above it, so
//!    fitted edges never leave a hairline gap between two colours.
//! 4. Outlines: marching squares at the mask's edge; loops smaller than
//!    `noise` px² are dropped.
//! 5. Curves: two [1 2 1] passes round each loop, then `fit_loop` (corners
//!    over `corner`°, then least-squares cubics within `tolerance` px).
//!
//! One shape per colour, a compound path filled even-odd. The colour
//! layers trace in parallel.

use onepaint_stroke::bezier::{AnchorKind, FillRule, PathAnchor, PathFill, PathSpec, Pt, Subpath};
use rayon::prelude::*;
use std::borrow::Cow;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TraceMode {
    #[default]
    Colour,
    Bw,
    /// Ink lines to open strokes along their middles (happypaint v0.252.13).
    Centerline,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TraceOptions {
    pub mode: TraceMode,
    /// Colour mode: how many colours (2..16).
    pub colours: usize,
    /// Black and white: lightness 0..255 below which a pixel is ink.
    pub threshold: u8,
    /// Colour mode: leave near-white areas empty (paper).
    pub ignore_white: bool,
    /// Drop outlines enclosing less than this many document px².
    pub noise: f64,
    /// Curve fit tolerance, document px. Higher = fewer points, smoother.
    pub tolerance: f64,
    /// Turns sharper than this (degrees) stay corners.
    pub corner: f64,
}

impl Default for TraceOptions {
    fn default() -> Self {
        Self { mode: TraceMode::Colour, colours: 6, threshold: 128, ignore_white: true, noise: 8.0, tolerance: 1.0, corner: 60.0 }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TraceResult {
    /// Bottom first.
    pub specs: Vec<PathSpec>,
    pub anchors: usize,
}

/// Working-size cap for the real trace (2048²).
pub const TRACE_MAX_PIXELS: usize = 2048 * 2048;
/// The preview's working-size cap.
pub const TRACE_PREVIEW_PIXELS: usize = 360 * 360;

/// Lightest channel value a colour may have and still be "white".
const WHITE_MIN: u8 = 230;

/// Box-average straight-alpha RGBA down by a whole factor so that w·h ≤
/// `max_pixels`, colour weighted by alpha (no dark fringes). Returns the
/// pixels, the size, and the factor (source px per working px).
pub fn downsample_rgba(rgba: &[u8], w: usize, h: usize, max_pixels: usize) -> (Cow<'_, [u8]>, usize, usize, usize) {
    if w * h <= max_pixels {
        return (Cow::Borrowed(rgba), w, h, 1);
    }
    let f = ((w * h) as f64 / max_pixels.max(1) as f64).sqrt().ceil() as usize;
    let (dw, dh) = (w.div_ceil(f), h.div_ceil(f));
    let mut out = vec![0u8; dw * dh * 4];
    out.par_chunks_mut(dw * 4).enumerate().for_each(|(y, row)| {
        let (y0, y1) = (y * f, ((y + 1) * f).min(h));
        for x in 0..dw {
            let (x0, x1) = (x * f, ((x + 1) * f).min(w));
            let (mut r, mut g, mut b, mut a) = (0u64, 0u64, 0u64, 0u64);
            for sy in y0..y1 {
                for px in rgba[(sy * w + x0) * 4..(sy * w + x1) * 4].as_chunks::<4>().0 {
                    let al = u64::from(px[3]);
                    r += u64::from(px[0]) * al;
                    g += u64::from(px[1]) * al;
                    b += u64::from(px[2]) * al;
                    a += al;
                }
            }
            let n = ((x1 - x0) * (y1 - y0)) as f64;
            let o = x * 4;
            if a > 0 {
                let af = a as f64;
                row[o] = (r as f64 / af).round() as u8;
                row[o + 1] = (g as f64 / af).round() as u8;
                row[o + 2] = (b as f64 / af).round() as u8;
            }
            row[o + 3] = (a as f64 / n).round() as u8;
        }
    });
    (Cow::Owned(out), dw, dh, f)
}

const NONE: u32 = u32::MAX;

/// Closed outlines of `field` ≥ `t` (row-major w × h, 0..255), in image
/// coordinates (pixel i covers [i, i+1]). Crossings are interpolated, so an
/// anti-aliased field gives sub-pixel edges; a two-valued one gives edges
/// through pixel-edge midpoints. Saddles: the cell's average decides.
pub fn contours(field: &[u8], w: usize, h: usize, t: f64) -> Vec<Vec<Pt>> {
    // Padded by one empty pixel all round: image pixel (x, y) is (x+1, y+1).
    let (ww, hh) = (w + 2, h + 2);
    let mut v = vec![0u8; ww * hh];
    for y in 0..h {
        v[(y + 1) * ww + 1..(y + 1) * ww + 1 + w].copy_from_slice(&field[y * w..y * w + w]);
    }
    let inside = |i: usize| f64::from(v[i]) >= t;
    // Per edge (by id): its crossing point and up to two neighbours.
    let mut slot: HashMap<usize, u32> = HashMap::new();
    let (mut pts, mut l1, mut l2): (Vec<Pt>, Vec<u32>, Vec<u32>) = (Vec::new(), Vec::new(), Vec::new());
    // Edges in the order they were first linked (the loops' order).
    let mut order: Vec<u32> = Vec::new();
    let cross = |i: usize, j: usize, x0: usize, y0: usize, horizontal: bool| -> Pt {
        let (a, b) = (f64::from(v[i]), f64::from(v[j]));
        let f = if a == b { 0.5 } else { (t - a) / (b - a) };
        let (x0, y0) = (x0 as f64, y0 as f64);
        if horizontal { [x0 + f - 0.5, y0 - 0.5] } else { [x0 - 0.5, y0 + f - 0.5] }
    };
    let put = |e: usize, p: &dyn Fn() -> Pt, slot: &mut HashMap<usize, u32>, pts: &mut Vec<Pt>, l1: &mut Vec<u32>, l2: &mut Vec<u32>| {
        slot.entry(e).or_insert_with(|| {
            pts.push(p());
            l1.push(NONE);
            l2.push(NONE);
            (pts.len() - 1) as u32
        });
    };
    let join = |e1: usize, e2: usize, slot: &HashMap<usize, u32>, l1: &mut Vec<u32>, l2: &mut Vec<u32>, order: &mut Vec<u32>| {
        let (s1, s2) = (slot[&e1], slot[&e2]);
        for (a, b) in [(s1, s2), (s2, s1)] {
            if l1[a as usize] == NONE {
                l1[a as usize] = b;
                order.push(a);
            } else {
                l2[a as usize] = b;
            }
        }
    };
    for y in 0..hh - 1 {
        let mut i = y * ww;
        let mut a = inside(i);
        let mut d = inside(i + ww);
        for x in 0..ww - 1 {
            let b = inside(i + 1);
            let c = inside(i + 1 + ww);
            if a == b && b == c && c == d {
                a = b;
                d = c;
                i += 1;
                continue;
            }
            // Edge ids: horizontal (x,y)-(x+1,y) = 2·(y·W+x), vertical +1.
            let (te, re, be, le) = (2 * i, 2 * (i + 1) + 1, 2 * (i + ww), 2 * i + 1);
            if a != b {
                put(te, &|| cross(i, i + 1, x, y, true), &mut slot, &mut pts, &mut l1, &mut l2);
            }
            if b != c {
                put(re, &|| cross(i + 1, i + 1 + ww, x + 1, y, false), &mut slot, &mut pts, &mut l1, &mut l2);
            }
            if d != c {
                put(be, &|| cross(i + ww, i + ww + 1, x, y + 1, true), &mut slot, &mut pts, &mut l1, &mut l2);
            }
            if a != d {
                put(le, &|| cross(i, i + ww, x, y, false), &mut slot, &mut pts, &mut l1, &mut l2);
            }
            let n = usize::from(a != b) + usize::from(b != c) + usize::from(d != c) + usize::from(a != d);
            if n == 2 {
                let mut e = [0usize; 2];
                let mut k = 0;
                for (on, id) in [(a != b, te), (b != c, re), (d != c, be), (a != d, le)] {
                    if on && k < 2 {
                        e[k] = id;
                        k += 1;
                    }
                }
                join(e[0], e[1], &slot, &mut l1, &mut l2, &mut order);
            } else {
                // Saddle: two opposite corners inside.
                let avg = (f64::from(v[i]) + f64::from(v[i + 1]) + f64::from(v[i + 1 + ww]) + f64::from(v[i + ww])) / 4.0;
                if (a && c) == (avg >= t) {
                    join(te, re, &slot, &mut l1, &mut l2, &mut order);
                    join(be, le, &slot, &mut l1, &mut l2, &mut order);
                } else {
                    join(te, le, &slot, &mut l1, &mut l2, &mut order);
                    join(re, be, &slot, &mut l1, &mut l2, &mut order);
                }
            }
            a = b;
            d = c;
            i += 1;
        }
    }
    let mut seen = vec![false; pts.len()];
    let mut loops = Vec::new();
    for start in order {
        if seen[start as usize] {
            continue;
        }
        let mut lp = Vec::new();
        let mut prev = NONE;
        let mut cur = start;
        while cur != NONE && !seen[cur as usize] {
            seen[cur as usize] = true;
            lp.push(pts[cur as usize]);
            let n1 = l1[cur as usize];
            let next = if n1 != prev { n1 } else { l2[cur as usize] };
            prev = cur;
            cur = next;
        }
        if lp.len() >= 3 {
            loops.push(lp);
        }
    }
    loops
}

/// Signed shoelace area of a closed polyline.
pub fn loop_area(lp: &[Pt]) -> f64 {
    let n = lp.len();
    let mut s = 0.0;
    for i in 0..n {
        let j = (i + n - 1) % n;
        s += lp[j][0] * lp[i][1] - lp[i][0] * lp[j][1];
    }
    s / 2.0
}

/// Two passes of a [1 2 1] average round a closed loop: takes the pixel
/// staircase out of a hard edge while a real corner stays a corner. Loops
/// under 8 points are left alone.
pub fn smooth_loop(lp: &[Pt], passes: usize) -> Vec<Pt> {
    let n = lp.len();
    let mut cur = lp.to_vec();
    if n < 8 {
        return cur;
    }
    for _ in 0..passes {
        cur = (0..n)
            .map(|i| {
                let (a, b, c) = (cur[(i + n - 1) % n], cur[i], cur[(i + 1) % n]);
                [(a[0] + 2.0 * b[0] + c[0]) / 4.0, (a[1] + 2.0 * b[1] + c[1]) / 4.0]
            })
            .collect();
    }
    cur
}

/// The palette (8-bit RGB) and each pixel's colour index (255 = not traced).
pub fn quantize(rgba: &[u8], w: usize, h: usize, colours: usize) -> (Vec<[u8; 3]>, Vec<u8>) {
    let n = w * h;
    // Median cut on at most ~40 000 pixels, taken on a regular stride.
    let step = (n / 40000).max(1);
    let sample: Vec<u8> = (0..n).step_by(step).flat_map(|p| rgba[p * 4..p * 4 + 4].iter().copied()).collect();
    let palette: Vec<[u8; 3]> = onepaint_color::median_cut::extract_palette(&sample, colours.clamp(2, 16))
        .iter()
        .filter_map(|hex| {
            let v = u32::from_str_radix(hex.trim_start_matches('#'), 16).ok()?;
            Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
        })
        .collect();
    let mut labels = vec![255u8; n];
    if palette.is_empty() {
        return (palette, labels);
    }
    // Nearest palette colour per 15-bit colour, filled as met.
    let mut lut = vec![-1i16; 32768];
    for (p, px) in rgba[..n * 4].as_chunks::<4>().0.iter().enumerate() {
        if px[3] < 128 {
            continue;
        }
        let key = (usize::from(px[0] >> 3) << 10) | (usize::from(px[1] >> 3) << 5) | usize::from(px[2] >> 3);
        if lut[key] < 0 {
            let q = |v: u8| i32::from((v >> 3) << 3) + 4;
            let (r, g, b) = (q(px[0]), q(px[1]), q(px[2]));
            let mut bd = i32::MAX;
            for (c, pc) in palette.iter().enumerate() {
                // Weighted RGB distance: green counts most.
                let (dr, dg, db) = (r - i32::from(pc[0]), g - i32::from(pc[1]), b - i32::from(pc[2]));
                let d = 2 * dr * dr + 4 * dg * dg + 3 * db * db;
                if d < bd {
                    bd = d;
                    lut[key] = c as i16;
                }
            }
        }
        labels[p] = lut[key] as u8;
    }
    (palette, labels)
}

// ── Curve fitting (happypaint `text/glyph-trace.ts` fitLoop) ─────────────

/// One cubic piece: from p0 with handles c1, c2 to p3.
pub type Cubic = [Pt; 4];

/// A fitted closed loop: the last piece ends where the first begins.
#[derive(Clone, Debug, Default)]
pub struct TracedLoop {
    pub pieces: Vec<Cubic>,
    /// Whether the start of each piece is a corner.
    pub corner: Vec<bool>,
}

fn sub(a: Pt, b: Pt) -> Pt {
    [a[0] - b[0], a[1] - b[1]]
}
fn add(a: Pt, b: Pt) -> Pt {
    [a[0] + b[0], a[1] + b[1]]
}
fn mul(a: Pt, s: f64) -> Pt {
    [a[0] * s, a[1] * s]
}
fn dot(a: Pt, b: Pt) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn len(a: Pt) -> f64 {
    a[0].hypot(a[1])
}
fn unit(a: Pt) -> Pt {
    let l = len(a);
    if l > 1e-12 { [a[0] / l, a[1] / l] } else { [1.0, 0.0] }
}

/// Indices of the corners of a closed loop.
pub fn find_corners(lp: &[Pt], corner_deg: f64, window: usize) -> Vec<usize> {
    let n = lp.len();
    if n < 8 {
        return Vec::new();
    }
    let turn: Vec<f64> = (0..n)
        .map(|i| {
            let a = unit(sub(lp[i], lp[(i + n - window % n) % n]));
            let b = unit(sub(lp[(i + window) % n], lp[i]));
            dot(a, b).clamp(-1.0, 1.0).acos().to_degrees()
        })
        .collect();
    (0..n)
        .filter(|&i| turn[i] >= corner_deg && (1..=window).all(|k| !(turn[(i + k) % n] > turn[i] || turn[(i + n - k % n) % n] >= turn[i])))
        .collect()
}

fn bez(c: &Cubic, t: f64) -> Pt {
    let u = 1.0 - t;
    let (a, b, cc, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    [a * c[0][0] + b * c[1][0] + cc * c[2][0] + d * c[3][0], a * c[0][1] + b * c[1][1] + cc * c[2][1] + d * c[3][1]]
}

fn chord_params(pts: &[Pt]) -> Vec<f64> {
    let mut u = vec![0.0];
    for i in 1..pts.len() {
        u.push(u[i - 1] + len(sub(pts[i], pts[i - 1])));
    }
    let total = u.last().copied().filter(|&v| v != 0.0).unwrap_or(1.0);
    u.iter().map(|v| v / total).collect()
}

/// Least-squares cubic through `pts` with fixed end tangents (Schneider).
fn fit_one(pts: &[Pt], u: &[f64], t1: Pt, t2: Pt) -> Cubic {
    let (p0, p3) = (pts[0], pts[pts.len() - 1]);
    let (mut c00, mut c01, mut c11, mut x0, mut x1) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (i, &p) in pts.iter().enumerate() {
        let t = u[i];
        let s = 1.0 - t;
        let (a1, a2) = (mul(t1, 3.0 * s * s * t), mul(t2, 3.0 * s * t * t));
        c00 += dot(a1, a1);
        c01 += dot(a1, a2);
        c11 += dot(a2, a2);
        let base = add(mul(p0, s * s * s + 3.0 * s * s * t), mul(p3, 3.0 * s * t * t + t * t * t));
        let tmp = sub(p, base);
        x0 += dot(a1, tmp);
        x1 += dot(a2, tmp);
    }
    let det = c00 * c11 - c01 * c01;
    let seg = len(sub(p3, p0));
    let (mut al, mut ar) = (0.0, 0.0);
    if det.abs() > 1e-12 {
        al = (x0 * c11 - x1 * c01) / det;
        ar = (c00 * x1 - c01 * x0) / det;
    }
    // Degenerate or backwards handles: a third of the chord.
    // (NaN counts as degenerate.)
    if al.partial_cmp(&(1e-6 * seg)) != Some(std::cmp::Ordering::Greater)
        || ar.partial_cmp(&(1e-6 * seg)) != Some(std::cmp::Ordering::Greater)
    {
        al = seg / 3.0;
        ar = al;
    }
    [p0, add(p0, mul(t1, al)), add(p3, mul(t2, ar)), p3]
}

/// Newton step improving each parameter toward the nearest curve point.
fn reparam(c: &Cubic, pts: &[Pt], u: &[f64]) -> Vec<f64> {
    let d1 = [mul(sub(c[1], c[0]), 3.0), mul(sub(c[2], c[1]), 3.0), mul(sub(c[3], c[2]), 3.0)];
    let d2 = [mul(sub(d1[1], d1[0]), 2.0), mul(sub(d1[2], d1[1]), 2.0)];
    let q1 = |t: f64| {
        let s = 1.0 - t;
        add(add(mul(d1[0], s * s), mul(d1[1], 2.0 * s * t)), mul(d1[2], t * t))
    };
    let q2 = |t: f64| add(mul(d2[0], 1.0 - t), mul(d2[1], t));
    u.iter()
        .zip(pts)
        .map(|(&t, &p)| {
            let d = sub(bez(c, t), p);
            let a = q1(t);
            let den = dot(a, a) + dot(d, q2(t));
            if den.abs() < 1e-12 { t } else { (t - dot(d, a) / den).clamp(0.0, 1.0) }
        })
        .collect()
}

/// Fit `pts` (a run, ends included) with cubics within `tol`, recursively.
fn fit_run(pts: &[Pt], t1: Pt, t2: Pt, tol: f64, out: &mut Vec<Cubic>, depth: usize) {
    if pts.len() == 2 {
        let d = len(sub(pts[1], pts[0])) / 3.0;
        out.push([pts[0], add(pts[0], mul(t1, d)), add(pts[1], mul(t2, d)), pts[1]]);
        return;
    }
    let mut u = chord_params(pts);
    let mut c = fit_one(pts, &u, t1, t2);
    let mut worst = 0.0;
    let mut split = pts.len() / 2;
    for _ in 0..4 {
        worst = 0.0;
        for i in 1..pts.len() - 1 {
            let e = len(sub(bez(&c, u[i]), pts[i]));
            if e > worst {
                worst = e;
                split = i;
            }
        }
        if worst <= tol {
            break;
        }
        u = reparam(&c, pts, &u);
        c = fit_one(pts, &u, t1, t2);
    }
    if worst <= tol || depth > 24 || pts.len() < 4 {
        out.push(c);
        return;
    }
    let split = split.clamp(1, pts.len() - 2);
    // The shared tangent at the split keeps the join smooth.
    let tm = unit(sub(pts[split - 1], pts[split + 1]));
    fit_run(&pts[..=split], t1, tm, tol, out, depth + 1);
    fit_run(&pts[split..], mul(tm, -1.0), t2, tol, out, depth + 1);
}

/// Fit an open run of points (happypaint `fitOpen`): its ends and its
/// sharpest turns are corners; `window` points either side measure a turn.
pub fn fit_open(pts: &[Pt], tolerance: f64, corner_deg: f64, window: usize) -> TracedLoop {
    let n = pts.len();
    if n < 2 {
        return TracedLoop::default();
    }
    if n == 2 {
        let (a, b) = (pts[0], pts[1]);
        let d = sub(b, a);
        let piece = [a, add(a, mul(d, 1.0 / 3.0)), add(a, mul(d, 2.0 / 3.0)), b];
        return TracedLoop { pieces: vec![piece], corner: vec![true] };
    }
    // Corners: the sharpest turns, away from the ends.
    let mut turn = vec![0.0; n];
    for i in window..n.saturating_sub(window) {
        let a = unit(sub(pts[i], pts[i - window]));
        let b = unit(sub(pts[i + window], pts[i]));
        turn[i] = dot(a, b).clamp(-1.0, 1.0).acos().to_degrees();
    }
    let mut cuts = vec![0];
    for i in window..n.saturating_sub(window) {
        if turn[i] >= corner_deg && (1..=window).all(|k| !(turn[i + k] > turn[i] || turn[i - k] >= turn[i])) {
            cuts.push(i);
        }
    }
    cuts.push(n - 1);
    let k = window.min(n - 1);
    let ahead = |i: usize| unit(sub(pts[(i + k).min(n - 1)], pts[i]));
    let behind = |i: usize| unit(sub(pts[i.saturating_sub(k)], pts[i]));
    let mut out = TracedLoop::default();
    for c in cuts.windows(2) {
        let (a, b) = (c[0], c[1]);
        if b <= a {
            continue;
        }
        let before = out.pieces.len();
        fit_run(&pts[a..=b], ahead(a), behind(b), tolerance, &mut out.pieces, 0);
        out.corner.extend((before..out.pieces.len()).map(|j| j == before));
    }
    out
}

/// Tangent leaving `lp[i]` forward (one-sided at a corner, centred otherwise).
fn tangent_at(lp: &[Pt], i: usize, corner: bool, forward: bool) -> Pt {
    const K: usize = 3;
    let n = lp.len();
    let (ahead, behind) = (lp[(i + K) % n], lp[(i + n - K % n) % n]);
    if corner {
        return if forward { unit(sub(ahead, lp[i])) } else { unit(sub(behind, lp[i])) };
    }
    let t = unit(sub(ahead, behind));
    if forward { t } else { mul(t, -1.0) }
}

/// Fit one closed loop with cubics, splitting at its corners.
pub fn fit_loop(lp: &[Pt], tolerance: f64, corner_deg: f64) -> TracedLoop {
    let n = lp.len();
    let found = find_corners(lp, corner_deg, 3);
    let is_corner = |i: usize| found.contains(&i);
    // A smooth loop (an "o"): split it in two at opposite points.
    let corners = if found.is_empty() { vec![0, n / 2] } else { found.clone() };
    let mut pieces: Vec<Cubic> = Vec::new();
    let mut flags: Vec<bool> = Vec::new();
    for k in 0..corners.len() {
        let (a, b) = (corners[k], corners[(k + 1) % corners.len()]);
        let mut run: Vec<Pt> = Vec::new();
        let mut i = a;
        loop {
            run.push(lp[i]);
            if (i == b && run.len() > 1) || run.len() > n + 1 {
                break;
            }
            i = (i + 1) % n;
        }
        let t1 = tangent_at(lp, a, is_corner(a), true);
        let t2 = tangent_at(lp, b, is_corner(b), false);
        let before = pieces.len();
        fit_run(&run, t1, t2, tolerance, &mut pieces, 0);
        flags.extend((before..pieces.len()).map(|j| j == before && is_corner(a)));
    }
    TracedLoop { pieces, corner: flags }
}

/// Fitted loops as closed subpaths, each point through `map`.
pub fn traced_to_subpaths(loops: &[TracedLoop], map: impl Fn(Pt) -> Pt) -> Vec<Subpath> {
    loops
        .iter()
        .filter(|l| l.pieces.len() >= 2)
        .map(|l| {
            let n = l.pieces.len();
            let anchors = (0..n)
                .map(|i| {
                    let c = &l.pieces[i];
                    let (p, o, ip) = (map(c[0]), map(c[1]), map(l.pieces[(i + n - 1) % n][2]));
                    PathAnchor {
                        x: p[0],
                        y: p[1],
                        out_x: Some(o[0] - p[0]),
                        out_y: Some(o[1] - p[1]),
                        in_x: Some(ip[0] - p[0]),
                        in_y: Some(ip[1] - p[1]),
                        kind: if l.corner.get(i).copied().unwrap_or(false) { AnchorKind::Corner } else { AnchorKind::Smooth },
                        radius: None,
                    }
                })
                .collect();
            Subpath { anchors, closed: true }
        })
        .collect()
}

fn outline(field: &[u8], w: usize, h: usize, t: f64, opts: &TraceOptions, factor: usize) -> Vec<Subpath> {
    let f = factor as f64;
    let min_area = opts.noise.max(0.0) / (f * f);
    let tol = (opts.tolerance / f).max(0.05);
    let fitted: Vec<TracedLoop> = contours(field, w, h, t)
        .into_iter()
        .filter(|l| loop_area(l).abs() >= min_area.max(0.5))
        .map(|l| fit_loop(&smooth_loop(&l, 2), tol, opts.corner))
        .collect();
    traced_to_subpaths(&fitted, |p| [p[0] * f, p[1] * f])
}

/// `specs` (document `doc_w` px wide) drawn over white into an `out_w` ×
/// `out_h` RGBA8 image: the dialog's preview.
pub fn preview_rgba(specs: &[PathSpec], doc_w: f64, out_w: u32, out_h: u32) -> Vec<u8> {
    let Some(mut pm) = tiny_skia::Pixmap::new(out_w.max(1), out_h.max(1)) else { return Vec::new() };
    pm.fill(tiny_skia::Color::WHITE);
    crate::render::draw(&mut pm.as_mut(), specs, None, [0.0, 0.0], f64::from(out_w) / doc_w.max(1.0), None);
    // Opaque over white, so premultiplied equals straight.
    pm.take()
}

fn filled(subpaths: Vec<Subpath>, rgb: [u8; 3]) -> PathSpec {
    PathSpec {
        subpaths,
        fill: Some(PathFill { color: rgb.map(|c| f32::from(c) / 255.0), opacity: 1.0, ..Default::default() }),
        fill_rule: Some(FillRule::Evenodd),
        ..Default::default()
    }
}

/// Trace straight-alpha sRGB pixels (w × h) into filled shapes in document
/// px (the image's top-left at 0, 0). `max_pixels` caps the working size
/// (the preview passes a small one).
pub fn trace_image(rgba: &[u8], w: usize, h: usize, opts: &TraceOptions, max_pixels: usize) -> TraceResult {
    if w == 0 || h == 0 || rgba.len() < w * h * 4 {
        return TraceResult::default();
    }
    let (data, sw, sh, factor) = downsample_rgba(rgba, w, h, max_pixels);
    let n = sw * sh;
    let mut specs = Vec::new();
    if matches!(opts.mode, TraceMode::Bw | TraceMode::Centerline) {
        // Darkness over white: 255 − lightness of the pixel on white.
        let field: Vec<u8> = data[..n * 4]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|d| {
                let lum = 0.2126 * f64::from(d[0]) + 0.7152 * f64::from(d[1]) + 0.0722 * f64::from(d[2]);
                ((255.0 - lum) * f64::from(d[3]) / 255.0).round() as u8
            })
            .collect();
        let t = 255.0 - f64::from(opts.threshold.clamp(1, 254)) + 0.5;
        if opts.mode == TraceMode::Centerline {
            specs.extend(crate::centerline_trace::trace_centerlines(&field, sw, sh, t, &data, opts, factor as f64));
        } else {
            let sub = outline(&field, sw, sh, t, opts, factor);
            if !sub.is_empty() {
                specs.push(filled(sub, [0, 0, 0]));
            }
        }
    } else {
        let (palette, labels) = quantize(&data, sw, sh, opts.colours);
        let mut count = vec![0usize; palette.len()];
        for &l in &labels {
            if l != 255 {
                count[l as usize] += 1;
            }
        }
        let mut keep: Vec<usize> = (0..palette.len())
            .filter(|&c| count[c] > 0 && !(opts.ignore_white && palette[c].iter().min().is_some_and(|&m| m >= WHITE_MIN)))
            .collect();
        keep.sort_by(|&p, &q| count[q].cmp(&count[p]).then(p.cmp(&q)));
        // rank[c] = position from the bottom; 255 = not traced.
        let mut rank = [255u8; 256];
        for (r, &c) in keep.iter().enumerate() {
            rank[c] = r as u8;
        }
        let layers: Vec<Option<PathSpec>> = (0..keep.len())
            .into_par_iter()
            .map(|r| {
                let field: Vec<u8> = labels
                    .iter()
                    .map(|&l| {
                        let k = rank[l as usize];
                        if k != 255 && usize::from(k) >= r { 255 } else { 0 }
                    })
                    .collect();
                let sub = outline(&field, sw, sh, 128.0, opts, factor);
                (!sub.is_empty()).then(|| filled(sub, palette[keep[r]]))
            })
            .collect();
        specs.extend(layers.into_iter().flatten());
    }
    let anchors = specs.iter().flat_map(|s| &s.subpaths).map(|sp| sp.anchors.len()).sum();
    TraceResult { specs, anchors }
}
