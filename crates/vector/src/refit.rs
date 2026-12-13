//! A flattened ring back to editable anchors, corners kept sharp (happypaint
//! `engine/vector/curve-refit.ts`). Polygon booleans return dense polylines;
//! this finds the corners (a sharp turn, or the ends of a long straight
//! stretch), keeps them as corners and fits smooth cubics to the runs
//! between, spending one anchor per 45° of turning. A circle comes back
//! with 8 smooth anchors, a rectangle with its 4 corners and no handles.

use onepaint_stroke::bezier::{AnchorKind, PathAnchor, Pt};

/// A vertex turning at least this much is a corner.
const CORNER_DEG: f64 = 32.0;
/// How much the outline may turn between one anchor and the next.
const MAX_TURN_DEG: f64 = 45.0;
/// A segment this many times the median is a straight stretch.
const LONG_FACTOR: f64 = 4.0;

fn sub(a: Pt, b: Pt) -> Pt {
    [a[0] - b[0], a[1] - b[1]]
}

fn len(p: Pt) -> f64 {
    p[0].hypot(p[1])
}

/// The turn at `b` going a → b → c, in degrees; 0 is straight.
fn turn_deg(a: Pt, b: Pt, c: Pt) -> f64 {
    let (u, v) = (sub(b, a), sub(c, b));
    let (lu, lv) = (len(u), len(v));
    if lu < 1e-12 || lv < 1e-12 {
        return 0.0;
    }
    ((u[0] * v[0] + u[1] * v[1]) / (lu * lv)).clamp(-1.0, 1.0).acos().to_degrees()
}

/// `count` − 1 indices spread evenly by accumulated turn over `cum`.
fn pick_evenly_by_turn(cum: &[f64], count: usize) -> Vec<usize> {
    let total = cum.last().copied().unwrap_or(0.0);
    let mut idx = Vec::new();
    let mut from = 0;
    for j in 1..count {
        let target = total * j as f64 / count as f64;
        let (mut best, mut best_d) = (from, f64::INFINITY);
        for (i, &c) in cum.iter().enumerate().skip(from) {
            let d = (c - target).abs();
            if d < best_d {
                (best_d, best) = (d, i);
            } else if c > target {
                break;
            }
        }
        if best > from {
            idx.push(best);
            from = best;
        }
    }
    idx
}

/// An open run thinned to about one anchor per `MAX_TURN_DEG`, ends kept.
fn thin_run(pts: &[Pt]) -> Vec<Pt> {
    if pts.len() <= 2 {
        return pts.to_vec();
    }
    let mut cum = vec![0.0];
    for i in 1..pts.len() - 1 {
        let last = cum[cum.len() - 1];
        cum.push(last + turn_deg(pts[i - 1], pts[i], pts[i + 1]));
    }
    let total = cum[cum.len() - 1];
    let (first, last) = (pts[0], pts[pts.len() - 1]);
    if total < 1e-9 {
        return vec![first, last];
    }
    let count = ((total / MAX_TURN_DEG - 1e-6).ceil() as usize).max(1);
    let mut out = vec![first];
    out.extend(pick_evenly_by_turn(&cum, count).into_iter().map(|i| pts[i]));
    out.push(last);
    out
}

/// A closed loop thinned the same way, the turn measured across the seam.
fn thin_closed(pts: &[Pt]) -> Vec<Pt> {
    let n = pts.len();
    if n <= 4 {
        return pts.to_vec();
    }
    let at = |i: usize| pts[i % n];
    let mut cum = vec![0.0];
    for i in 1..=n {
        let last = cum[cum.len() - 1];
        cum.push(last + turn_deg(at(i - 1), at(i), at(i + 1)));
    }
    let total = cum[cum.len() - 1];
    if total < 1e-9 {
        return pts.to_vec();
    }
    let count = ((total / MAX_TURN_DEG - 1e-6).ceil() as usize).max(3);
    let mut out = vec![pts[0]];
    out.extend(pick_evenly_by_turn(&cum, count).into_iter().filter(|&i| i < n).map(at));
    if out.len() >= 3 { out } else { pts.to_vec() }
}

/// Handle length over chord for a cubic spanning `turn` radians of arc:
/// (4/3)·tan(θ/4) of the radius over the chord 2R·sin(θ/2).
fn handle_fraction(turn: f64) -> f64 {
    if turn < 1e-6 {
        return 1.0 / 3.0;
    }
    let t = turn.min(std::f64::consts::PI * 0.9);
    (4.0 / 3.0) * (t / 4.0).tan() / (2.0 * (t / 2.0).sin())
}

/// Tangent-continuous handles through `pts`, each segment's sized from its
/// own turn.
fn smooth_anchors(pts: &[Pt], closed: bool) -> Vec<PathAnchor> {
    let n = pts.len();
    if n < 2 {
        return pts.iter().map(|p| PathAnchor::corner(p[0], p[1])).collect();
    }
    let at = |i: isize| -> Pt { if closed { pts[i.rem_euclid(n as isize) as usize] } else { pts[i.clamp(0, n as isize - 1) as usize] } };
    let tan: Vec<Pt> = (0..n as isize)
        .map(|i| {
            let dir = sub(at(i + 1), at(i - 1));
            let l = len(dir);
            if l > 1e-12 {
                return [dir[0] / l, dir[1] / l];
            }
            let fb = sub(at(i + 1), at(i));
            let fl = len(fb);
            if fl > 1e-12 { [fb[0] / fl, fb[1] / fl] } else { [0.0, 0.0] }
        })
        .collect();
    let mut anchors: Vec<PathAnchor> =
        pts.iter().map(|p| PathAnchor { x: p[0], y: p[1], kind: AnchorKind::Smooth, ..Default::default() }).collect();
    let segs = if closed { n } else { n - 1 };
    for i in 0..segs {
        let j = (i + 1) % n;
        let chord = len(sub(pts[j], pts[i]));
        if chord < 1e-12 {
            continue;
        }
        let dot = (tan[i][0] * tan[j][0] + tan[i][1] * tan[j][1]).clamp(-1.0, 1.0);
        let d = chord * handle_fraction(dot.acos());
        anchors[i].out_x = Some(tan[i][0] * d);
        anchors[i].out_y = Some(tan[i][1] * d);
        anchors[j].in_x = Some(-tan[j][0] * d);
        anchors[j].in_y = Some(-tan[j][1] * d);
    }
    for (a, t) in anchors.iter_mut().zip(&tan) {
        if len(*t) < 1e-12 {
            *a = PathAnchor::corner(a.x, a.y);
        }
    }
    anchors
}

/// A closed ring (first point not repeated) as anchors: corners sharp,
/// smooth runs fitted (`refitClosedRing`).
pub fn refit_closed_ring(points: &[Pt]) -> Vec<PathAnchor> {
    let n = points.len();
    if n < 3 {
        return points.iter().map(|p| PathAnchor::corner(p[0], p[1])).collect();
    }
    let at = |i: usize| points[i % n];
    let mut corner: Vec<bool> = (0..n).map(|i| turn_deg(at(i + n - 1), at(i), at(i + 1)) >= CORNER_DEG).collect();
    let seg_len: Vec<f64> = (0..n).map(|i| len(sub(at(i + 1), at(i)))).collect();
    let mut sorted = seg_len.clone();
    sorted.sort_by(f64::total_cmp);
    let median = sorted[n / 2];
    let long: Vec<bool> = seg_len.iter().map(|&l| median > 0.0 && l > LONG_FACTOR * median).collect();
    if long.iter().any(|&x| x) && !long.iter().all(|&x| x) {
        for i in 0..n {
            if long[i] || long[(i + n - 1) % n] {
                corner[i] = true;
            }
        }
    }
    let corners: Vec<usize> = (0..n).filter(|&i| corner[i]).collect();
    if corners.is_empty() {
        return smooth_anchors(&thin_closed(points), true);
    }
    let mut anchors = Vec::new();
    for (c, &start) in corners.iter().enumerate() {
        let end = corners[(c + 1) % corners.len()];
        let mut run = Vec::new();
        let mut i = start;
        loop {
            run.push(at(i));
            if i % n == end % n && run.len() > 1 || run.len() > n {
                break;
            }
            i += 1;
        }
        let mut ra = smooth_anchors(&thin_run(&run), false);
        let k = ra.len() - 1;
        ra[0].kind = AnchorKind::Corner;
        (ra[0].in_x, ra[0].in_y) = (None, None);
        ra[k].kind = AnchorKind::Corner;
        (ra[k].out_x, ra[k].out_y) = (None, None);
        if ra.len() == 2 {
            (ra[0].out_x, ra[0].out_y) = (None, None);
            (ra[1].in_x, ra[1].in_y) = (None, None);
        }
        ra.pop();
        anchors.extend(ra);
    }
    anchors
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_square_comes_back_as_its_four_corners() {
        let sq = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        let a = refit_closed_ring(&sq);
        assert_eq!(a.len(), 4);
        for (a, p) in a.iter().zip(sq) {
            assert_eq!([a.x, a.y], p);
            assert_eq!(a.kind, AnchorKind::Corner);
            assert!(!a.has_in() && !a.has_out());
        }
    }

    #[test]
    fn a_circle_gets_eight_smooth_anchors_on_the_rim() {
        let ring: Vec<Pt> = (0..96)
            .map(|i| {
                let t = i as f64 / 96.0 * std::f64::consts::TAU;
                [100.0 * t.cos(), 100.0 * t.sin()]
            })
            .collect();
        let a = refit_closed_ring(&ring);
        assert_eq!(a.len(), 8);
        assert!(a.iter().all(|a| a.kind == AnchorKind::Smooth && (a.x.hypot(a.y) - 100.0).abs() < 1e-9));
    }
}
