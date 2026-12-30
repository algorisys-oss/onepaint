//! Offset Path and Outline Stroke (happypaint `engine/vector/offset.ts`).
//! Both sweep a disc of radius r along polylines: the union of a rectangle
//! per segment, a cap at each open end and a join at each bend, cut from or
//! added to a shape's area. Results are refitted to editable anchors.

use onepaint_stroke::bezier::{LineCap, LineJoin, PathFill, PathSpec, Pt};

use crate::pathfinder::{MultiPoly, Ring, multi_poly_to_subpaths, spec_area, subpath_points, subtract, union};

/// A polyline; a closed one joins its last point back to the first.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub pts: Vec<Pt>,
    pub closed: bool,
}

/// Sides on a disc: the chord strays under 0.25 px, at least 24 so the
/// refit reads a round join as a curve.
fn disc_segments(r: f64) -> usize {
    if r <= 0.25 {
        return 24;
    }
    ((std::f64::consts::PI / (1.0 - 0.25 / r).acos()).ceil() as usize).clamp(24, 96)
}

fn disc(c: Pt, r: f64) -> Ring {
    let n = disc_segments(r);
    (0..n)
        .map(|i| {
            let a = i as f64 / n as f64 * std::f64::consts::TAU;
            [c[0] + a.cos() * r, c[1] + a.sin() * r]
        })
        .collect()
}

/// The turn at b going a → b → c, radians.
fn turn(a: Pt, b: Pt, c: Pt) -> f64 {
    let (ux, uy, vx, vy) = (b[0] - a[0], b[1] - a[1], c[0] - b[0], c[1] - b[1]);
    let (lu, lv) = (ux.hypot(uy), vx.hypot(vy));
    if lu < 1e-12 || lv < 1e-12 {
        return 0.0;
    }
    ((ux * vx + uy * vy) / (lu * lv)).clamp(-1.0, 1.0).acos()
}

/// The arc step (segment length over radius) that keeps a round join's
/// chords within 0.25 px of the circle, and at least 24 per turn.
fn arc_step(r: f64) -> f64 {
    let fine = 2.0 * (1.0 - 0.25 / r.max(0.25)).max(0.0).acos();
    fine.clamp(1e-3, std::f64::consts::TAU / 24.0)
}

fn unit(a: Pt, b: Pt) -> Pt {
    let l = (b[0] - a[0]).hypot(b[1] - a[1]);
    let l = if l == 0.0 { 1.0 } else { l };
    [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
}

/// The miter tip at `cur`, outside the bend: the bevel triangle's two outer
/// corners with the tip between them (the bevel stroke covers the rest).
fn miter_tip(prev: Pt, cur: Pt, next: Pt, r: f64, t: f64) -> Ring {
    let (e1, e2) = (unit(prev, cur), unit(cur, next));
    let s = if e1[0] * e2[1] - e1[1] * e2[0] > 0.0 { -1.0 } else { 1.0 };
    let a = [cur[0] + s * -e1[1] * r, cur[1] + s * e1[0] * r];
    let b = [cur[0] + s * -e2[1] * r, cur[1] + s * e2[0] * r];
    let (mx, my) = ((a[0] + b[0]) / 2.0 - cur[0], (a[1] + b[1]) / 2.0 - cur[1]);
    let ml = mx.hypot(my);
    let ml = if ml == 0.0 { 1.0 } else { ml };
    let reach = r / (t / 2.0).cos();
    vec![cur, a, [cur[0] + mx / ml * reach, cur[1] + my / ml * reach], b]
}

fn cleaned(line: &Line) -> Vec<Pt> {
    let mut pts: Vec<Pt> = Vec::with_capacity(line.pts.len());
    for &p in &line.pts {
        if p[0].is_finite() && p[1].is_finite() && pts.last().is_none_or(|q: &Pt| (p[0] - q[0]).hypot(p[1] - q[1]) > 1e-9) {
            pts.push(p);
        }
    }
    if line.closed && pts.len() > 1 {
        let (f, l) = (pts[0], pts[pts.len() - 1]);
        if (f[0] - l[0]).hypot(f[1] - l[1]) < 1e-9 {
            pts.pop();
        }
    }
    pts
}

/// Everything within `r` of the polylines, as Canvas 2D strokes a line of
/// width 2r: `cap` at open ends, `join` at bends (a miter longer than
/// `miter_limit` × r is bevelled). Built by `i_overlay`'s stroker, which
/// unions the pieces exactly; happypaint unions rectangles, discs and
/// wedges, which comes to the same area.
pub fn sweep(lines: &[Line], r: f64, cap: LineCap, join: LineJoin, miter_limit: f64) -> MultiPoly {
    use i_overlay::mesh::float::stroke::offset::StrokeOffset;
    use i_overlay::mesh::float::style::{LineCap as Cap, LineJoin as Join, StrokeStyle};
    if r.is_nan() || r <= 0.0 {
        return Vec::new();
    }
    let step = arc_step(r);
    let icap = || match cap {
        LineCap::Butt => Cap::Butt,
        LineCap::Round => Cap::Round(step),
        LineCap::Square => Cap::Square,
    };
    let style = StrokeStyle::new(2.0 * r)
        .line_join(if join == LineJoin::Round { Join::Round(step) } else { Join::Bevel })
        .start_cap(icap())
        .end_cap(icap());
    let mut parts: Vec<MultiPoly> = Vec::new();
    let (mut open, mut closed): (Vec<Vec<Pt>>, Vec<Vec<Pt>>) = (Vec::new(), Vec::new());
    for line in lines {
        let pts = cleaned(line);
        match pts.len() {
            0 => {}
            1 => {
                if cap == LineCap::Round {
                    parts.push(vec![vec![disc(pts[0], r)]]);
                }
            }
            n => {
                if join == LineJoin::Miter {
                    let range = if line.closed { 0..n } else { 1..n - 1 };
                    for i in range {
                        let (prev, cur, next) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
                        let t = turn(prev, cur, next);
                        if t > 1e-6 && 1.0 / (t / 2.0).cos() <= miter_limit {
                            parts.push(vec![vec![miter_tip(prev, cur, next, r, t)]]);
                        }
                    }
                }
                if line.closed && n > 2 { closed.push(pts) } else { open.push(pts) }
            }
        }
    }
    if !open.is_empty() {
        parts.push(open.stroke(style.clone(), false));
    }
    if !closed.is_empty() {
        parts.push(closed.stroke(style, true));
    }
    match parts.len() {
        0 => Vec::new(),
        _ => union(&parts.iter().collect::<Vec<_>>()),
    }
}

/// Polylines cut into dashes, as SVG does: the pattern runs along each line
/// from its start, an odd-length list repeats twice, a closed line includes
/// its closing segment. Every dash is an open line.
pub fn dash_lines(lines: &[Line], dash: &[f64]) -> Vec<Line> {
    let pattern: Vec<f64> = if dash.len() % 2 == 1 { dash.iter().chain(dash).copied().collect() } else { dash.to_vec() };
    let total: f64 = pattern.iter().sum();
    if pattern.is_empty() || total.is_nan() || total <= 0.0 || pattern.iter().any(|d| d.is_nan() || *d < 0.0) {
        return lines.to_vec();
    }
    let mut out = Vec::new();
    for line in lines {
        let mut pts = line.pts.clone();
        if line.closed && pts.len() > 1 {
            pts.push(pts[0]);
        }
        let Some(&first) = pts.first() else { continue };
        let (mut k, mut left, mut on) = (0usize, pattern[0], true);
        let mut cur = vec![first];
        for i in 0..pts.len().saturating_sub(1) {
            let (mut a, b) = (pts[i], pts[i + 1]);
            let mut seg = (b[0] - a[0]).hypot(b[1] - a[1]);
            while seg > 1e-12 {
                let step = seg.min(left);
                let t = step / seg;
                let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                if on {
                    cur.push(p);
                }
                a = p;
                seg -= step;
                left -= step;
                if left <= 1e-12 {
                    if on && cur.len() > 1 {
                        out.push(Line { pts: std::mem::take(&mut cur), closed: false });
                    }
                    on = !on;
                    k = (k + 1) % pattern.len();
                    left = pattern[k];
                    cur = vec![p];
                }
            }
        }
        if on && cur.len() > 1 {
            out.push(Line { pts: cur, closed: false });
        }
    }
    out
}

fn lines_of(spec: &PathSpec) -> Vec<Line> {
    onepaint_stroke::corners::geometry_of(spec).iter().map(|s| Line { pts: subpath_points(s), closed: s.closed }).collect()
}

fn solid(mp: MultiPoly) -> MultiPoly {
    mp.into_iter().filter(|p| p.first().is_some_and(|r| r.len() >= 3)).collect()
}

/// The shape `d` px outside (d > 0) or inside (d < 0) `spec`, in its style,
/// with round corners; `None` when nothing is left. An open path offsets
/// outward only, as the shape running `d` round it, filled with its stroke
/// colour when it had no fill.
pub fn offset_spec(spec: &PathSpec, d: f64) -> Option<PathSpec> {
    if !d.is_finite() || d == 0.0 {
        return None;
    }
    let area = spec_area(spec);
    let result = if area.is_empty() {
        if d < 0.0 {
            return None;
        }
        sweep(&lines_of(spec), d, LineCap::Round, LineJoin::Round, 4.0)
    } else {
        let outline: Vec<Line> = area.iter().flatten().map(|r| Line { pts: r.clone(), closed: true }).collect();
        let band = sweep(&outline, d.abs(), LineCap::Round, LineJoin::Round, 4.0);
        if d > 0.0 { union(&[&area, &band]) } else { subtract(&area, &[&band]) }
    };
    let subpaths = multi_poly_to_subpaths(&solid(result));
    if subpaths.is_empty() {
        return None;
    }
    let mut out = PathSpec { subpaths, symbol: None, id: None, ..spec.clone() };
    if area.is_empty()
        && out.fill.is_none()
        && let Some(s) = &out.stroke
    {
        out.fill = Some(PathFill { color: s.color, opacity: s.opacity, ..Default::default() });
    }
    Some(out)
}

/// Outline Stroke: the stroke as filled shapes, in paint order: the fill
/// (when there is one) as its own shape without the stroke, keeping the id,
/// then the stroke's outline in the stroke's colour. Brush strokes outline
/// with round ends and corners and no dashes. Empty when there is no
/// stroke.
pub fn outline_stroke_specs(spec: &PathSpec) -> Vec<PathSpec> {
    // An appearance stack outlines every stroke in it, in order (v0.250.0);
    // arrowheads are already outlines.
    if onepaint_stroke::appearance::splits(spec) {
        if onepaint_stroke::appearance::any_art(spec) {
            // A brush's artwork is the stroke's outline: its filled pieces as
            // they are, its lines outlined (v0.265.0).
            return onepaint_stroke::appearance::expand_appearance(spec)
                .into_iter()
                .flat_map(|p| if p.stroke.is_some() { outline_stroke_specs(&p) } else { vec![p] })
                .collect();
        }
        let parts = onepaint_stroke::appearance::paints_of(spec);
        if !parts.iter().any(|p| p.stroke.as_ref().is_some_and(|s| s.size > 0.0)) {
            return Vec::new();
        }
        return parts
            .iter()
            .flat_map(|p| match p.stroke {
                Some(_) => outline_stroke_specs(p),
                // Arrowheads are new shapes: only a real fill keeps the id.
                None if p.fill.is_some() => {
                    let id = p.id.clone().filter(|_| p.head == Default::default());
                    vec![PathSpec { symbol: None, id, head: Default::default(), ..p.clone() }]
                }
                None => Vec::new(),
            })
            .collect();
    }
    let Some(s) = spec.stroke.as_ref().filter(|s| s.size > 0.0) else { return Vec::new() };
    let plain = s.is_plain();
    let solid_lines = lines_of(spec);
    let dash =
        s.dash.as_deref().filter(|d| plain && !d.is_empty() && d.iter().all(|v| v.is_finite() && *v >= 0.0) && d.iter().any(|v| *v > 0.0));
    let lines = match dash {
        Some(d) => dash_lines(&solid_lines, d),
        None => solid_lines,
    };
    let (cap, join, limit) = if plain {
        (s.cap.unwrap_or_default(), s.join.unwrap_or_default(), s.miter_limit.unwrap_or(4.0))
    } else {
        (LineCap::Round, LineJoin::Round, 4.0)
    };
    // A width profile outlines its real union (v0.248.0).
    let subpaths = if crate::widths::has_widths(Some(s)) {
        crate::widths::width_subpaths(&crate::widths::width_outline(spec))
    } else {
        multi_poly_to_subpaths(&solid(sweep(&lines, s.size / 2.0, cap, join, limit)))
    };
    if subpaths.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    if spec.fill.is_some() {
        // The kept fill is the outline as drawn (corners and roughen made real).
        out.push(PathSpec { stroke: None, symbol: None, ..onepaint_stroke::corners::bake_corners(spec).into_owned() });
    }
    out.push(PathSpec {
        subpaths,
        fill: Some(PathFill { color: s.color, opacity: s.opacity, ..Default::default() }),
        fill_rule: crate::widths::has_widths(Some(s)).then_some(onepaint_stroke::bezier::FillRule::Nonzero),
        ..Default::default()
    });
    out
}

#[cfg(test)]
mod tests {
    //! Ported from `offset.test.ts`.
    use super::*;
    use onepaint_stroke::bezier::{AnchorKind, PathAnchor, PathStroke, StrokeKind, Subpath};
    use onepaint_stroke::shape::KAPPA;
    use std::f64::consts::PI;

    fn near(got: f64, want: f64) {
        assert!(((got - want) / want).abs() < 0.01, "{got} vs {want}");
    }

    fn filled(spec: &PathSpec) -> f64 {
        spec_area(spec)
            .iter()
            .map(|p| {
                p.iter()
                    .enumerate()
                    .map(|(k, r)| {
                        let n = r.len();
                        let a: f64 = (0..n).map(|i| r[i][0] * r[(i + 1) % n][1] - r[(i + 1) % n][0] * r[i][1]).sum::<f64>().abs() / 2.0;
                        if k == 0 { a } else { -a }
                    })
                    .sum::<f64>()
            })
            .sum()
    }

    fn plain(size: f64, color: [f32; 3], opacity: f32, cap: LineCap) -> PathStroke {
        PathStroke { kind: Some(StrokeKind::Plain), size, color, opacity, cap: Some(cap), ..Default::default() }
    }

    fn square(s: f64) -> PathSpec {
        let pts = [[0.0, 0.0], [s, 0.0], [s, s], [0.0, s]];
        PathSpec {
            subpaths: vec![Subpath { anchors: pts.iter().map(|p| PathAnchor::corner(p[0], p[1])).collect(), closed: true }],
            fill: Some(PathFill { color: [1.0, 0.0, 0.0], opacity: 1.0, ..Default::default() }),
            stroke: Some(plain(4.0, [0.0, 0.0, 1.0], 1.0, LineCap::Butt)),
            ..Default::default()
        }
    }

    fn line(cap: LineCap) -> PathSpec {
        PathSpec {
            subpaths: vec![Subpath { anchors: vec![PathAnchor::corner(0.0, 0.0), PathAnchor::corner(100.0, 0.0)], closed: false }],
            stroke: Some(plain(10.0, [0.0, 0.0, 0.0], 0.5, cap)),
            ..Default::default()
        }
    }

    fn circle(r: f64) -> PathSpec {
        let k = r * KAPPA;
        let a = |x: f64, y: f64, ix: f64, iy: f64| PathAnchor {
            x,
            y,
            in_x: Some(ix),
            in_y: Some(iy),
            out_x: Some(-ix),
            out_y: Some(-iy),
            kind: AnchorKind::Smooth,
            radius: None,
        };
        PathSpec {
            subpaths: vec![Subpath {
                anchors: vec![a(r, 0.0, 0.0, -k), a(0.0, r, k, 0.0), a(-r, 0.0, 0.0, k), a(0.0, -r, -k, 0.0)],
                closed: true,
            }],
            fill: Some(PathFill { color: [0.0; 3], opacity: 1.0, ..Default::default() }),
            ..Default::default()
        }
    }

    #[test]
    fn offset_grows_and_shrinks_a_shape() {
        let out = offset_spec(&square(100.0), 10.0).unwrap_or_default();
        near(filled(&out), 120.0 * 120.0 - (4.0 - PI) * 100.0);
        assert_eq!(out.fill.as_ref().map(|f| f.color), Some([1.0, 0.0, 0.0]));
        assert_eq!(out.stroke.as_ref().map(|s| s.size), Some(4.0));
        let inner = offset_spec(&square(100.0), -10.0).unwrap_or_default();
        near(filled(&inner), 6400.0);
        assert_eq!(inner.subpaths[0].anchors.len(), 4);
        for d in [20.0, -20.0] {
            let r = offset_spec(&circle(50.0), d).unwrap_or_default();
            for a in &r.subpaths[0].anchors {
                assert!((a.x.hypot(a.y) - (50.0 + d)).abs() < 0.8, "{d}: {}", a.x.hypot(a.y));
            }
        }
        assert!(offset_spec(&square(100.0), -60.0).is_none());
        let cap = offset_spec(&line(LineCap::Butt), 10.0).unwrap_or_default();
        near(filled(&cap), 2000.0 + 100.0 * PI);
        assert_eq!(cap.fill.as_ref().map(|f| f.opacity), Some(0.5));
        assert!(offset_spec(&line(LineCap::Butt), -10.0).is_none());
    }

    #[test]
    fn outline_stroke_caps() {
        let butt = outline_stroke_specs(&line(LineCap::Butt));
        assert_eq!(butt.len(), 1);
        near(filled(&butt[0]), 1000.0);
        assert_eq!(butt[0].fill.as_ref().map(|f| (f.color, f.opacity)), Some(([0.0; 3], 0.5)));
        assert!(butt[0].stroke.is_none());
        near(filled(&outline_stroke_specs(&line(LineCap::Square))[0]), 1100.0);
        near(filled(&outline_stroke_specs(&line(LineCap::Round))[0]), 1000.0 + 25.0 * PI);
    }

    #[test]
    fn outline_stroke_keeps_the_fill_as_its_own_shape() {
        let out = outline_stroke_specs(&square(100.0));
        assert_eq!(out.len(), 2);
        assert!(out[0].stroke.is_none());
        assert_eq!(out[0].fill.as_ref().map(|f| f.color), Some([1.0, 0.0, 0.0]));
        assert_eq!(out[1].fill.as_ref().map(|f| f.color), Some([0.0, 0.0, 1.0]));
        assert_eq!(out[1].subpaths.len(), 2);
        near(filled(&out[1]), 104.0 * 104.0 - 96.0 * 96.0 - (4.0 - PI) * 4.0);
        assert!(sweep(&[], 5.0, LineCap::Round, LineJoin::Round, 4.0).is_empty());
        assert!(outline_stroke_specs(&PathSpec::default()).is_empty());
    }

    #[test]
    fn outline_joins_and_dashes() {
        let with = |join: LineJoin, limit: Option<f64>| {
            let mut s = square(100.0);
            if let Some(st) = s.stroke.as_mut() {
                st.join = Some(join);
                st.miter_limit = limit;
            }
            filled(&outline_stroke_specs(&s)[1])
        };
        let ring = 104.0 * 104.0 - 96.0 * 96.0;
        near(with(LineJoin::Miter, None), ring);
        near(with(LineJoin::Bevel, None), ring - 8.0);
        near(with(LineJoin::Round, None), ring - (4.0 - PI) * 4.0);
        near(with(LineJoin::Miter, Some(1.2)), ring - 8.0);

        let dashed = |cap| {
            let mut l = line(cap);
            if let Some(s) = l.stroke.as_mut() {
                s.dash = Some(vec![10.0, 10.0]);
            }
            outline_stroke_specs(&l)
        };
        let butt = &dashed(LineCap::Butt)[0];
        assert_eq!(butt.subpaths.len(), 5);
        near(filled(butt), 500.0);
        near(filled(&dashed(LineCap::Square)[0]), 1000.0);

        let pts = |ls: Vec<Line>| ls.into_iter().map(|l| l.pts).collect::<Vec<_>>();
        let d = dash_lines(&[Line { pts: vec![[0.0, 0.0], [15.0, 0.0], [15.0, 15.0]], closed: false }], &[8.0, 4.0]);
        assert_eq!(
            pts(d),
            vec![vec![[0.0, 0.0], [8.0, 0.0]], vec![[12.0, 0.0], [15.0, 0.0], [15.0, 5.0]], vec![[15.0, 9.0], [15.0, 15.0]]]
        );
        let sq4 = dash_lines(&[Line { pts: vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]], closed: true }], &[5.0]);
        assert_eq!(
            pts(sq4),
            vec![
                vec![[0.0, 0.0], [5.0, 0.0]],
                vec![[10.0, 0.0], [10.0, 5.0]],
                vec![[10.0, 10.0], [5.0, 10.0]],
                vec![[0.0, 10.0], [0.0, 5.0]]
            ]
        );
    }
}
