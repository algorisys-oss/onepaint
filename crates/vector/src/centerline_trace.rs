//! Centre-line trace (happypaint `vector/centerline-trace.ts`, v0.252.13):
//! ink lines become open stroked paths along their middles, one editable
//! stroke per drawn line, where the outline trace gives each line two edges
//! and a fill.
//!
//! 1. Ink: a pixel is ink when its darkness is above the threshold.
//! 2. Width: an exact Euclidean distance transform (Felzenszwalb–
//!    Huttenlocher) gives each ink pixel its distance to the paper.
//! 3. Thinning: Zhang–Suen, then a pass that removes the staircase pixels
//!    it leaves on diagonals, so every line pixel has two neighbours.
//! 4. Graph: line ends and junctions (a cluster of junction pixels is one)
//!    are nodes, the pixel runs between them edges; runs with no node loops.
//! 5. Spurs no longer than the line is wide are dropped; a junction left
//!    with two edges joins them, and the two branches that run straight
//!    through a crossing join too.
//! 6. Curves: two [1 2 1] passes, then cubic fits; each line gets its
//!    median width, a width profile where it tapers, round caps and joins,
//!    and the mean colour of its ink.

use crate::image_trace::{TraceOptions, fit_loop, fit_open, traced_to_subpaths};
use onepaint_stroke::bezier::{AnchorKind, LineCap, LineJoin, PathAnchor, PathSpec, PathStroke, Pt, StrokeKind, Subpath, WidthPoint};

// ── 2. Distance transform ──

const INF: f64 = 1e20;

/// 1-D squared distance transform of `f[..n]` into `d` (Felzenszwalb).
fn dt1(f: &[f64], n: usize, d: &mut [f64], v: &mut [usize], z: &mut [f64]) {
    let parab = |q: usize, p: usize| (f[q] + (q * q) as f64 - (f[p] + (p * p) as f64)) / (2.0 * q as f64 - 2.0 * p as f64);
    let mut k = 0usize;
    v[0] = 0;
    z[0] = -INF;
    z[1] = INF;
    for q in 1..n {
        let mut s = parab(q, v[k]);
        while s <= z[k] {
            k -= 1;
            s = parab(q, v[k]);
        }
        k += 1;
        v[k] = q;
        z[k] = s;
        z[k + 1] = INF;
    }
    k = 0;
    for (q, out) in d.iter_mut().enumerate().take(n) {
        while z[k + 1] < q as f64 {
            k += 1;
        }
        let dq = q as f64 - v[k] as f64;
        *out = dq * dq + f[v[k]];
    }
}

/// Euclidean distance from each ink pixel to the nearest paper pixel (0 on
/// paper). Outside the image counts as paper.
pub fn distance_to_paper(mask: &[u8], w: usize, h: usize) -> Vec<f32> {
    let (ww, hh) = (w + 2, h + 2);
    let mut g = vec![0.0f64; ww * hh];
    for y in 1..=h {
        for x in 1..=w {
            if mask[(y - 1) * w + (x - 1)] != 0 {
                g[y * ww + x] = INF;
            }
        }
    }
    let m = ww.max(hh);
    let (mut f, mut d, mut v, mut z) = (vec![0.0; m], vec![0.0; m], vec![0usize; m], vec![0.0; m + 1]);
    for x in 0..ww {
        for y in 0..hh {
            f[y] = g[y * ww + x];
        }
        dt1(&f, hh, &mut d, &mut v, &mut z);
        for y in 0..hh {
            g[y * ww + x] = d[y];
        }
    }
    for y in 0..hh {
        f[..ww].copy_from_slice(&g[y * ww..(y + 1) * ww]);
        dt1(&f, ww, &mut d, &mut v, &mut z);
        g[y * ww..(y + 1) * ww].copy_from_slice(&d[..ww]);
    }
    let mut out = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            out[y * w + x] = g[(y + 1) * ww + (x + 1)].sqrt() as f32;
        }
    }
    out
}

// ── 3. Thinning ──

/// Neighbours clockwise from north: N NE E SE S SW W NW.
const DX: [i32; 8] = [0, 1, 1, 1, 0, -1, -1, -1];
const DY: [i32; 8] = [-1, -1, 0, 1, 1, 1, 0, -1];

fn ring(s: &[u8], w: usize, h: usize, x: usize, y: usize) -> [u8; 8] {
    let mut r = [0u8; 8];
    for k in 0..8 {
        let (nx, ny) = (x as i32 + DX[k], y as i32 + DY[k]);
        if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
            r[k] = s[ny as usize * w + nx as usize];
        }
    }
    r
}

/// Removing an 8-simple point keeps the skeleton's shape: its ink
/// neighbours form one 8-connected piece, and its paper neighbours that
/// touch it side-on one 4-connected piece.
fn is_simple(r: &[u8; 8]) -> bool {
    let parts = |want: u8, touch: &dyn Fn(usize, usize) -> bool, counts: &dyn Fn(usize) -> bool| {
        let mut seen = [false; 8];
        let mut n = 0;
        for k in 0..8 {
            if seen[k] || r[k] != want {
                continue;
            }
            let mut hit = false;
            let mut todo = vec![k];
            seen[k] = true;
            while let Some(i) = todo.pop() {
                hit |= counts(i);
                for j in 0..8 {
                    if !seen[j] && r[j] == want && touch(i, j) {
                        seen[j] = true;
                        todo.push(j);
                    }
                }
            }
            n += usize::from(hit);
        }
        n
    };
    let cheb = |i: usize, j: usize| (DX[i] - DX[j]).abs().max((DY[i] - DY[j]).abs()) == 1;
    let side = |i: usize, j: usize| (DX[i] - DX[j]).abs() + (DY[i] - DY[j]).abs() == 1;
    parts(1, &cheb, &|_| true) == 1 && parts(0, &side, &|k| k % 2 == 0) == 1
}

/// Zhang–Suen thinning, then the staircase clean-up; a new mask (0 or 1).
pub fn thin(mask: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut s: Vec<u8> = mask.iter().map(|&v| u8::from(v != 0)).collect();
    let mut del = Vec::new();
    let mut changed = true;
    while changed {
        changed = false;
        for pass in 0..2 {
            del.clear();
            for y in 0..h {
                for x in 0..w {
                    let i = y * w + x;
                    if s[i] == 0 {
                        continue;
                    }
                    let r = ring(&s, w, h, x, y);
                    let b: u8 = r.iter().sum();
                    if !(2..=6).contains(&b) {
                        continue;
                    }
                    let a = (0..8).filter(|&k| r[k] == 0 && r[(k + 1) % 8] != 0).count();
                    if a != 1 {
                        continue;
                    }
                    // P2=N P4=E P6=S P8=W
                    let keep = if pass == 0 {
                        (r[0] & r[2] & r[4]) != 0 || (r[2] & r[4] & r[6]) != 0
                    } else {
                        (r[0] & r[2] & r[6]) != 0 || (r[0] & r[4] & r[6]) != 0
                    };
                    if !keep {
                        del.push(i);
                    }
                }
            }
            for &i in &del {
                s[i] = 0;
            }
            changed |= !del.is_empty();
        }
    }
    // Staircase clean-up: drop simple points that are not line ends.
    changed = true;
    while changed {
        changed = false;
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if s[i] == 0 {
                    continue;
                }
                let r = ring(&s, w, h, x, y);
                if r.iter().sum::<u8>() >= 2 && is_simple(&r) {
                    s[i] = 0;
                    changed = true;
                }
            }
        }
    }
    s
}

// ── 4–5. Graph ──

/// One line of the skeleton.
#[derive(Clone, Debug, PartialEq)]
pub struct CenterLine {
    /// Pixel centres, in order.
    pub pts: Vec<Pt>,
    pub closed: bool,
    /// Skeleton pixel indices along the line (for width and colour).
    pub pix: Vec<usize>,
}

/// cos 150°: two branches closer than 30° to a straight line are one line.
const STRAIGHT: f64 = 0.866;

fn center(i: usize, w: usize) -> Pt {
    [(i % w) as f64 + 0.5, (i / w) as f64 + 0.5]
}

const NONE: i32 = -1;

/// The skeleton's lines: node to node, plus closed loops; spurs pruned.
pub fn skeleton_lines(s: &[u8], w: usize, h: usize, dist: &[f32]) -> Vec<CenterLine> {
    let n = w * h;
    let nb = |i: usize| -> Vec<usize> {
        let (x, y) = ((i % w) as i32, (i / w) as i32);
        (0..8)
            .filter_map(|k| {
                let (nx, ny) = (x + DX[k], y + DY[k]);
                (nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h && s[ny as usize * w + nx as usize] != 0)
                    .then_some(ny as usize * w + nx as usize)
            })
            .collect()
    };
    let mut deg = vec![0u8; n];
    for i in 0..n {
        if s[i] != 0 {
            deg[i] = nb(i).len() as u8;
        }
    }
    // Nodes: line ends, and clusters of junction pixels (one node each).
    let mut node = vec![NONE; n];
    let mut node_pts: Vec<Pt> = Vec::new();
    let mut node_width: Vec<f64> = Vec::new();
    for i in 0..n {
        if s[i] == 0 || node[i] >= 0 || deg[i] == 2 {
            continue;
        }
        let id = node_pts.len() as i32;
        let (mut sx, mut sy, mut cnt, mut wmax) = (0.0, 0.0, 0.0, 0.0f64);
        node[i] = id;
        let mut stack = vec![i];
        while let Some(p) = stack.pop() {
            let c = center(p, w);
            sx += c[0];
            sy += c[1];
            cnt += 1.0;
            wmax = wmax.max(f64::from(dist[p]));
            if deg[p] < 3 {
                continue; // a line end is a node on its own
            }
            for q in nb(p) {
                if node[q] < 0 && deg[q] >= 3 {
                    node[q] = id;
                    stack.push(q);
                }
            }
        }
        node_pts.push([sx / cnt, sy / cnt]);
        node_width.push(2.0 * wmax - 1.0);
    }
    // Edges: walk from every node pixel along runs of two-neighbour pixels.
    struct Edge {
        a: usize,
        b: usize,
        pix: Vec<usize>,
    }
    let mut used = vec![false; n];
    let mut edges: Vec<Edge> = Vec::new();
    let mut seen_pair = std::collections::HashSet::new();
    for i in 0..n {
        if node[i] < 0 {
            continue;
        }
        for q0 in nb(i) {
            if node[q0] == node[i] {
                continue;
            }
            if node[q0] >= 0 {
                // Two nodes side by side: one short edge.
                if seen_pair.insert((i.min(q0), i.max(q0))) {
                    edges.push(Edge { a: node[i] as usize, b: node[q0] as usize, pix: vec![i, q0] });
                }
                continue;
            }
            if used[q0] {
                continue;
            }
            let mut pix = vec![i];
            let (mut prev, mut cur) = (i, q0);
            let mut end = NONE;
            for _ in 0..n {
                pix.push(cur);
                if node[cur] >= 0 {
                    end = node[cur];
                    break;
                }
                used[cur] = true;
                let next = nb(cur)
                    .into_iter()
                    .find(|&q| q != prev && !(node[q] >= 0 && node[q] == node[i] && pix.len() < 3) && (node[q] >= 0 || !used[q]));
                let Some(next) = next else { break };
                prev = cur;
                cur = next;
            }
            if end >= 0 {
                edges.push(Edge { a: node[i] as usize, b: end as usize, pix });
            }
        }
    }
    // Loops: two-neighbour pixels no walk reached.
    let mut loops: Vec<CenterLine> = Vec::new();
    for i in 0..n {
        if s[i] == 0 || node[i] >= 0 || used[i] {
            continue;
        }
        let mut pix = Vec::new();
        let (mut prev, mut cur) = (usize::MAX, i);
        for _ in 0..n {
            used[cur] = true;
            pix.push(cur);
            let Some(next) = nb(cur).into_iter().find(|&q| q != prev && !used[q]) else { break };
            prev = cur;
            cur = next;
        }
        if pix.len() >= 4 {
            loops.push(CenterLine { pts: pix.iter().map(|&p| center(p, w)).collect(), closed: true, pix });
        }
    }
    // Spurs: an end-to-junction edge no longer than the line is wide there.
    let mut count = vec![0i32; node_pts.len()];
    for e in &edges {
        count[e.a] += 1;
        count[e.b] += 1;
    }
    let mut live: Vec<Edge> = edges.into_iter().filter(|e| e.a != e.b || e.pix.len() > 4).collect();
    for _ in 0..3 {
        let mut keep = Vec::new();
        let mut dropped = false;
        for e in live {
            let is_end = |id: usize| count[id] == 1;
            let junction = if is_end(e.a) {
                Some(e.b)
            } else if is_end(e.b) {
                Some(e.a)
            } else {
                None
            };
            let spur = junction
                .is_some_and(|j| !(is_end(e.a) && is_end(e.b)) && count[j] >= 3 && e.pix.len() as f64 <= 3f64.max(node_width[j] * 1.2));
            if spur {
                count[e.a] -= 1;
                count[e.b] -= 1;
                dropped = true;
            } else {
                keep.push(e);
            }
        }
        live = keep;
        if !dropped {
            break;
        }
    }
    // Join through nodes left with exactly two edges, and the straightest
    // pair of branches through a junction (a crossing, a T's bar).
    struct Line {
        nodes: Vec<usize>,
        pix: Vec<usize>,
    }
    let reversed = |l: &Line| Line { nodes: l.nodes.iter().rev().copied().collect(), pix: l.pix.iter().rev().copied().collect() };
    let mut lines: Vec<Line> = live.into_iter().map(|e| Line { nodes: vec![e.a, e.b], pix: e.pix }).collect();
    let mut merged = true;
    while merged {
        merged = false;
        // Line ends by node, in first-seen order (as a JS Map iterates).
        let mut at: Vec<(usize, Vec<usize>)> = Vec::new();
        for (k, l) in lines.iter().enumerate() {
            for id in [l.nodes[0], l.nodes[l.nodes.len() - 1]] {
                match at.iter_mut().find(|(n, _)| *n == id) {
                    Some((_, ks)) => ks.push(k),
                    None => at.push((id, vec![k])),
                }
            }
        }
        for (id, ends) in &at {
            let id = *id;
            let mut ks = ends.clone();
            if ks.len() >= 2 && count[id] >= 3 {
                let dir = |k: usize| -> Pt {
                    let l = &lines[k];
                    let pix: Vec<usize> = if l.nodes[0] == id { l.pix.clone() } else { l.pix.iter().rev().copied().collect() };
                    let m = (pix.len() - 1).min(10);
                    let (a, b) = (center(pix[0], w), center(pix[m], w));
                    let d = (b[0] - a[0]).hypot(b[1] - a[1]);
                    let d = if d == 0.0 { 1.0 } else { d };
                    [(b[0] - a[0]) / d, (b[1] - a[1]) / d]
                };
                let mut best = None;
                let mut best_dot = -STRAIGHT;
                for i in 0..ks.len() {
                    for j in i + 1..ks.len() {
                        if ks[i] == ks[j] {
                            continue;
                        }
                        let (a, b) = (dir(ks[i]), dir(ks[j]));
                        let dt = a[0] * b[0] + a[1] * b[1];
                        if dt < best_dot {
                            best_dot = dt;
                            best = Some([ks[i], ks[j]]);
                        }
                    }
                }
                let Some(best) = best else { continue };
                ks = best.to_vec();
            } else if ks.len() != 2 || ks[0] == ks[1] {
                continue;
            }
            let (p, q) = (&lines[ks[0]], &lines[ks[1]]);
            let pp = if p.nodes[p.nodes.len() - 1] == id { Line { nodes: p.nodes.clone(), pix: p.pix.clone() } } else { reversed(p) };
            let qq = if q.nodes[0] == id { Line { nodes: q.nodes.clone(), pix: q.pix.clone() } } else { reversed(q) };
            let joined = Line {
                nodes: pp.nodes.iter().chain(&qq.nodes[1..]).copied().collect(),
                pix: pp.pix.iter().chain(&qq.pix[1..]).copied().collect(),
            };
            let (hi, lo) = (ks[0].max(ks[1]), ks[0].min(ks[1]));
            lines.remove(hi);
            lines[lo] = joined;
            merged = true;
            break;
        }
    }
    let mut out: Vec<CenterLine> = lines
        .into_iter()
        .map(|l| {
            let mut pts: Vec<Pt> = l.pix.iter().map(|&p| center(p, w)).collect();
            // End at the junction's centre, so lines meet at one point.
            let (a, b) = (l.nodes[0], l.nodes[l.nodes.len() - 1]);
            if count[a] >= 3 {
                pts[0] = node_pts[a];
            }
            if count[b] >= 3 {
                let last = pts.len() - 1;
                pts[last] = node_pts[b];
            }
            let closed = a == b && l.pix.len() > 4;
            CenterLine { pts, closed, pix: l.pix }
        })
        .collect();
    out.extend(loops);
    out
}

// ── 6. Curves ──

fn smooth_open(pts: &[Pt], passes: usize) -> Vec<Pt> {
    let mut cur = pts.to_vec();
    for _ in 0..passes {
        if cur.len() < 3 {
            return cur;
        }
        let mut next = cur.clone();
        for i in 1..cur.len() - 1 {
            next[i] = [(cur[i - 1][0] + 2.0 * cur[i][0] + cur[i + 1][0]) / 4.0, (cur[i - 1][1] + 2.0 * cur[i][1] + cur[i + 1][1]) / 4.0];
        }
        cur = next;
    }
    cur
}

fn smooth_closed(pts: &[Pt], passes: usize) -> Vec<Pt> {
    let n = pts.len();
    let mut cur = pts.to_vec();
    for _ in 0..passes {
        cur = (0..n)
            .map(|i| {
                let (a, p, b) = (cur[(i + n - 1) % n], cur[i], cur[(i + 1) % n]);
                [(a[0] + 2.0 * p[0] + b[0]) / 4.0, (a[1] + 2.0 * p[1] + b[1]) / 4.0]
            })
            .collect();
    }
    cur
}

/// An open fitted run as one open subpath through `map`.
fn open_subpath(t: &crate::image_trace::TracedLoop, map: impl Fn(Pt) -> Pt) -> Option<Subpath> {
    let n = t.pieces.len();
    if n == 0 {
        return None;
    }
    let anchors = (0..=n)
        .map(|i| {
            let p = map(if i < n { t.pieces[i][0] } else { t.pieces[n - 1][3] });
            let corner = i == 0 || i == n || t.corner.get(i).copied().unwrap_or(false);
            let mut a = PathAnchor { kind: if corner { AnchorKind::Corner } else { AnchorKind::Smooth }, ..PathAnchor::corner(p[0], p[1]) };
            if i < n {
                let o = map(t.pieces[i][1]);
                (a.out_x, a.out_y) = (Some(o[0] - p[0]), Some(o[1] - p[1]));
            }
            if i > 0 {
                let c = map(t.pieces[i - 1][2]);
                (a.in_x, a.in_y) = (Some(c[0] - p[0]), Some(c[1] - p[1]));
            }
            a
        })
        .collect();
    Some(Subpath { anchors, closed: false })
}

fn median(v: &[f64]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    s[s.len() / 2]
}

/// Trace the ink of `field` (darkness 0..255, w × h working px) above `t`
/// into open stroked paths in document px (`factor` document px per working
/// px). `rgba` (the same working pixels) gives each line its ink colour;
/// `opts` gives the noise floor, fit tolerance and corner angle.
pub fn trace_centerlines(field: &[u8], w: usize, h: usize, t: f64, rgba: &[u8], opts: &TraceOptions, factor: f64) -> Vec<PathSpec> {
    let mask: Vec<u8> = field.iter().map(|&v| u8::from(f64::from(v) > t)).collect();
    let dist = distance_to_paper(&mask, w, h);
    let skel = thin(&mask, w, h);
    let lines = skeleton_lines(&skel, w, h, &dist);
    let tol = (opts.tolerance / factor).max(0.05);
    let map = |p: Pt| [p[0] * factor, p[1] * factor];
    let mut specs = Vec::new();
    for l in lines {
        // A middle pixel of a k px line is ceil(k / 2) from the paper: 2·d − ½
        // is within ½ px of k for odd and even k.
        let widths: Vec<f64> = l.pix.iter().map(|&p| (2.0 * f64::from(dist[p]) - 0.5).max(1.0)).collect();
        let size = median(&widths);
        let len: f64 = l.pts.windows(2).map(|q| (q[1][0] - q[0][0]).hypot(q[1][1] - q[0][1])).sum();
        if len * size * factor * factor < opts.noise.max(1.0) {
            continue;
        }
        let sub = if l.closed {
            let pts = if l.pts.first() == l.pts.last() { &l.pts[..l.pts.len() - 1] } else { &l.pts[..] };
            if pts.len() < 4 {
                continue;
            }
            traced_to_subpaths(&[fit_loop(&smooth_closed(pts, 2), tol, opts.corner)], map).into_iter().next()
        } else {
            open_subpath(&fit_open(&smooth_open(&l.pts, 2), tol, opts.corner, 3), map)
        };
        let Some(sub) = sub else { continue };
        // Ink colour: the mean of the line's pixels.
        let mut rgb = [0.0f64; 3];
        for &p in &l.pix {
            for (c, v) in rgb.iter_mut().enumerate() {
                *v += f64::from(rgba[p * 4 + c]);
            }
        }
        let k = l.pix.len().max(1) as f64;
        // A width profile where the ink tapers: 9 samples along the line, as
        // a multiplier of the median; none when it is even within 15 %.
        let mut profile = None;
        if !l.closed && widths.len() >= 9 && size > 1.5 {
            const S: usize = 9;
            let samples: Vec<WidthPoint> = (0..S)
                .map(|s| {
                    let t = s as f64 / (S - 1) as f64;
                    let c = (t * (widths.len() - 1) as f64).round() as usize;
                    let win = &widths[c.saturating_sub(2)..(c + 3).min(widths.len())];
                    WidthPoint { t, w: (median(win) / size).clamp(0.2, 3.0) }
                })
                .collect();
            if samples.iter().any(|q| (q.w - 1.0).abs() > 0.15) {
                profile = Some(samples);
            }
        }
        specs.push(PathSpec {
            subpaths: vec![sub],
            stroke: Some(PathStroke {
                kind: Some(StrokeKind::Plain),
                brush_id: "plain".into(),
                size: (size * factor).max(0.5),
                cap: Some(LineCap::Round),
                join: Some(LineJoin::Round),
                color: rgb.map(|v| (v / k / 255.0) as f32),
                opacity: 1.0,
                widths: profile,
                ..Default::default()
            }),
            ..Default::default()
        });
    }
    specs
}
