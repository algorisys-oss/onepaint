//! Elbow routes for connectors (happypaint `connectors.ts`, `elbowRoute`,
//! itself from yappydraw's `utils/routing.ts`): horizontal and vertical runs
//! that leave and enter each shape square to its side and steer around the
//! other shapes, found by A* on a sparse grid.

use onepaint_stroke::bezier::Pt;

/// How far a route's grid lines stay off a shape.
pub(crate) const MARGIN: f64 = 15.0;
const GRID_OFFSET: f64 = 20.0;
const CLEARANCE: f64 = 10.0;
const MIN_RUN: f64 = 12.0;
const TURN: f64 = 100.0;
const JOG_PENALTY: f64 = 400.0;
const MAX_ITERATIONS: usize = 8000;
const GRID_MERGE: f64 = 2.0;
/// A grid with more lines a side is not searched (plain elbow).
const MAX_GRID: usize = 256;
/// How far apart two connectors run side by side, and what a px run along
/// another one costs.
const LANE_GAP: f64 = MIN_RUN;
const LANE_COST: f64 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    const ALL: [Side; 4] = [Side::Left, Side::Right, Side::Top, Side::Bottom];

    /// The side a normal points out of.
    pub fn of(n: Pt) -> Self {
        match n[0].abs() >= n[1].abs() {
            true if n[0] >= 0.0 => Side::Right,
            true => Side::Left,
            false if n[1] >= 0.0 => Side::Bottom,
            false => Side::Top,
        }
    }

    fn dir(self) -> Pt {
        match self {
            Side::Left => [-1.0, 0.0],
            Side::Right => [1.0, 0.0],
            Side::Top => [0.0, -1.0],
            Side::Bottom => [0.0, 1.0],
        }
    }

    fn horizontal(self) -> bool {
        matches!(self, Side::Left | Side::Right)
    }

    fn opposite(self) -> Self {
        match self {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
            Side::Top => Side::Bottom,
            Side::Bottom => Side::Top,
        }
    }

    fn out(self, p: Pt) -> Pt {
        let d = self.dir();
        [p[0] + d[0] * GRID_OFFSET, p[1] + d[1] * GRID_OFFSET]
    }
}

/// A run of another connector: y fixed (`h`) or x fixed, at `c`.
#[derive(Clone, Copy, Debug)]
pub struct LaneRun {
    pub h: bool,
    pub c: f64,
    pub lo: f64,
    pub hi: f64,
}

/// A shape's box `[x, y, w, h]`; `own` when the connector joins it: it then
/// blocks only a run that goes into it.
#[derive(Clone, Copy, Debug)]
pub struct Obstacle {
    pub bx: [f64; 4],
    pub own: bool,
}

fn clean_path(points: Vec<Pt>) -> Vec<Pt> {
    let same = |a: f64, b: f64| (a - b).abs() < 0.1;
    let mut out: Vec<Pt> = Vec::with_capacity(points.len());
    for p in points {
        if let Some(q) = out.last() {
            if same(q[0], p[0]) && same(q[1], p[1]) {
                continue;
            }
            if let Some(o) = out.len().checked_sub(2).map(|i| out[i])
                && ((same(o[0], q[0]) && same(q[0], p[0])) || (same(o[1], q[1]) && same(q[1], p[1])))
            {
                out.pop();
            }
        }
        out.push(p);
    }
    out
}

/// An elbow with nothing in the way: out of each side, then a turn or two.
fn simple_elbow(start: Pt, end: Pt, s0: Option<Side>, s1: Option<Side>) -> Vec<Pt> {
    let mut pts = vec![start];
    if s0.is_none() && s1.is_none() {
        let mx = (start[0] + end[0]) / 2.0;
        pts.extend([[mx, start[1]], [mx, end[1]], end]);
        return two_at_least(clean_path(pts), end);
    }
    let a = s0.map_or(start, |s| s.out(start));
    let b = s1.map_or(end, |s| s.out(end));
    pts.push(a);
    pts.push(match (s0, s1) {
        (_, Some(s)) if s.horizontal() => [a[0], b[1]],
        (_, Some(_)) => [b[0], a[1]],
        (Some(s), None) if s.horizontal() => [a[0], end[1]],
        _ => [end[0], a[1]],
    });
    pts.extend([b, end]);
    two_at_least(clean_path(pts), end)
}

/// A route is a line even where its ends meet.
fn two_at_least(mut pts: Vec<Pt>, end: Pt) -> Vec<Pt> {
    if pts.len() < 2 {
        pts.push(end);
    }
    pts
}

/// Sorted grid lines with near ones merged; those in `keep` survive.
fn merge(mut v: Vec<f64>, keep: [f64; 2]) -> Vec<f64> {
    v.sort_by(f64::total_cmp);
    let kept = |x: f64| keep.iter().any(|k| (k - x).abs() < 0.1);
    let mut out: Vec<f64> = Vec::with_capacity(v.len());
    for x in v {
        match out.last_mut() {
            Some(last) if x - *last < GRID_MERGE => {
                if kept(x) && !kept(*last) {
                    *last = x;
                }
            }
            _ => out.push(x),
        }
    }
    out
}

/// A binary heap of grid cells ordered by `f`, ties broken as happypaint's.
#[derive(Default)]
struct Heap(Vec<usize>);

impl Heap {
    fn push(&mut self, i: usize, f: &[f64]) {
        let h = &mut self.0;
        h.push(i);
        let mut k = h.len() - 1;
        while k > 0 {
            let p = (k - 1) / 2;
            if f[h[p]] <= f[h[k]] {
                break;
            }
            h.swap(p, k);
            k = p;
        }
    }

    fn pop(&mut self, f: &[f64]) -> Option<usize> {
        let h = &mut self.0;
        let last = h.pop()?;
        let Some(top) = h.first().copied() else { return Some(last) };
        h[0] = last;
        let mut k = 0;
        loop {
            let mut m = k;
            for c in [2 * k + 1, 2 * k + 2] {
                if c < h.len() && f[h[c]] < f[h[m]] {
                    m = c;
                }
            }
            if m == k {
                return Some(top);
            }
            h.swap(m, k);
            k = m;
        }
    }
}

/// An orthogonal route from `start` (leaving side `s0`) to `end` (arriving
/// on side `s1`) around `obstacles`, beside the `lanes` of other connectors.
/// It has two points or more.
pub fn elbow_route(start: Pt, end: Pt, obstacles: &[Obstacle], s0: Option<Side>, s1: Option<Side>, lanes: &[LaneRun]) -> Vec<Pt> {
    let plain = || simple_elbow(start, end, s0, s1);
    if obstacles.is_empty() && lanes.is_empty() {
        return plain();
    }
    let (mut xs, mut ys) = (vec![start[0], end[0]], vec![start[1], end[1]]);
    for l in lanes {
        (if l.h { &mut ys } else { &mut xs }).extend([l.c - LANE_GAP, l.c + LANE_GAP]);
    }
    if obstacles.is_empty() {
        xs.push((start[0] + end[0]) / 2.0);
        ys.push((start[1] + end[1]) / 2.0);
    }
    for Obstacle { bx: [x, y, w, h], .. } in obstacles {
        xs.extend([x - MARGIN, x + w + MARGIN, x + w / 2.0]);
        ys.extend([y - MARGIN, y + h + MARGIN, y + h / 2.0]);
    }
    for (p, s) in [(start, s0), (end, s1)] {
        if let Some(s) = s {
            let q = s.out(p);
            xs.push(q[0]);
            ys.push(q[1]);
        }
    }
    let (xs, ys) = (merge(xs, [start[0], end[0]]), merge(ys, [start[1], end[1]]));
    if xs.len() > MAX_GRID || ys.len() > MAX_GRID {
        return plain();
    }
    let find = |v: &[f64], c: f64| v.iter().position(|x| (x - c).abs() < 0.1);
    let (Some(sx), Some(sy), Some(ex), Some(ey)) = (find(&xs, start[0]), find(&ys, start[1]), find(&xs, end[0]), find(&ys, end[1])) else {
        return plain();
    };
    let (w, h) = (xs.len(), ys.len());
    let (si, ei) = (sy * w + sx, ey * w + ex);
    let to_go = |x: f64, y: f64| (x - end[0]).abs() + (y - end[1]).abs();
    // A box grown by `pad` holds the point.
    let holds = |b: &[f64; 4], pad: f64, x: f64, y: f64| x > b[0] - pad && x < b[0] + b[2] + pad && y > b[1] - pad && y < b[1] + b[3] + pad;
    let lane_cost = |a: Pt, b: Pt| -> f64 {
        let across = (a[1] - b[1]).abs() < 0.1;
        let (c, u, v) = if across { (a[1], a[0], b[0]) } else { (a[0], a[1], b[1]) };
        lanes
            .iter()
            .filter(|l| l.h == across && (l.c - c).abs() <= 0.5)
            .map(|l| (u.max(v).min(l.hi) - u.min(v).max(l.lo)).max(0.0) * LANE_COST)
            .sum()
    };
    let mut g = vec![f64::INFINITY; w * h];
    let mut f = vec![0.0; w * h];
    let mut run = vec![0.0; w * h];
    let mut parent: Vec<Option<usize>> = vec![None; w * h];
    let mut across: Vec<Option<bool>> = vec![None; w * h];
    let mut closed = vec![false; w * h];
    let mut heap = Heap::default();
    g[si] = 0.0;
    f[si] = to_go(start[0], start[1]);
    heap.push(si, &f);
    for _ in 0..MAX_ITERATIONS {
        let Some(cur) = heap.pop(&f) else { break };
        if closed[cur] {
            continue;
        }
        if cur == ei {
            let mut path: Vec<Pt> = std::iter::successors(Some(cur), |c| parent[*c]).map(|c| [xs[c % w], ys[c / w]]).collect();
            path.reverse();
            return two_at_least(clean_path(path), end);
        }
        closed[cur] = true;
        let (cx, cy) = (cur % w, cur / w);
        let p = [xs[cx], ys[cy]];
        for side in Side::ALL {
            let next = match side {
                Side::Left if cx > 0 => cur - 1,
                Side::Right if cx + 1 < w => cur + 1,
                Side::Top if cy > 0 => cur - w,
                Side::Bottom if cy + 1 < h => cur + w,
                _ => continue,
            };
            // Out of the start's side, into the end's.
            let wrong_way = (cur == si && s0.is_some_and(|s| s != side)) || (next == ei && s1.is_some_and(|s| s.opposite() != side));
            if closed[next] || wrong_way {
                continue;
            }
            let q = [xs[next % w], ys[next / w]];
            let mid = [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0];
            let at_ends = cur == si || next == ei || next == si;
            if obstacles.iter().any(|o| holds(&o.bx, if o.own || at_ends { -3.0 } else { CLEARANCE }, mid[0], mid[1])) {
                continue;
            }
            let len = (q[0] - p[0]).abs() + (q[1] - p[1]).abs();
            let turning = across[cur].is_some_and(|a| a != side.horizontal());
            let jog = turning && run[cur] > 0.0 && run[cur] < MIN_RUN;
            let ng = g[cur]
                + len
                + if turning { TURN } else { 0.0 }
                + if jog { JOG_PENALTY } else { 0.0 }
                + if obstacles.iter().any(|o| holds(&o.bx, -1.0, q[0], q[1])) { 500.0 } else { 0.0 }
                + lane_cost(p, q);
            if ng < g[next] {
                g[next] = ng;
                f[next] = ng + to_go(q[0], q[1]);
                parent[next] = Some(cur);
                run[next] = if turning || across[cur].is_none() { len } else { run[cur] + len };
                across[next] = Some(side.horizontal());
                heap.push(next, &f);
            }
        }
    }
    plain()
}
