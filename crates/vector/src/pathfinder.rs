//! Pathfinder and Shape Builder (happypaint `engine/vector/pathfinder.ts`):
//! shapes flattened to rings (curves to 0.25 px), combined with polygon
//! booleans (`i_overlay`), and refitted to editable anchors
//! (`refit::refit_closed_ring`). A result is a new shape: it takes a donor
//! shape's style, fills even-odd, and has no id or symbol link.

use i_overlay::core::fill_rule::FillRule as Rule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::overlay::FloatOverlay;
use i_overlay::float::simplify::SimplifyShape;
use onepaint_stroke::bezier::{FillRule, PathSpec, Pt, Subpath, segment_controls};

use crate::refit::refit_closed_ring;

pub type Ring = Vec<Pt>;
/// An outer ring, then its holes.
pub type Poly = Vec<Ring>;
pub type MultiPoly = Vec<Poly>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathfinderOp {
    /// Unite: one shape covering them all, in the front shape's style.
    Union,
    /// Minus Front: the backmost shape less every shape in front of it.
    Subtract,
    /// Where all the shapes overlap.
    Intersect,
    /// Where an odd number of shapes overlap.
    Exclude,
    /// Every piece their outlines make, each in the style of the shape on
    /// top of it.
    Divide,
}

/// How far a flattened curve may stray from the true one, document px.
const FLATTEN_TOLERANCE: f64 = 0.25;
const FLATTEN_MAX_DEPTH: u32 = 16;
/// Most shapes Divide and Shape Builder take: they visit every subset.
pub const DIVIDE_MAX: usize = 8;
/// Pieces smaller than this (px²) are float noise.
const SLIVER: f64 = 0.5;

fn flatten_cubic(p: [Pt; 4], out: &mut Vec<Pt>, depth: u32) {
    let [p0, p1, p2, p3] = p;
    if depth >= FLATTEN_MAX_DEPTH {
        out.push(p3);
        return;
    }
    let (dx, dy) = (p3[0] - p0[0], p3[1] - p0[1]);
    let chord = dx.hypot(dy);
    let (d1, d2) = if chord < 1e-12 {
        ((p1[0] - p0[0]).hypot(p1[1] - p0[1]), (p2[0] - p0[0]).hypot(p2[1] - p0[1]))
    } else {
        (((p1[0] - p0[0]) * dy - (p1[1] - p0[1]) * dx).abs() / chord, ((p2[0] - p0[0]) * dy - (p2[1] - p0[1]) * dx).abs() / chord)
    };
    if d1.max(d2) <= FLATTEN_TOLERANCE {
        out.push(p3);
        return;
    }
    let mid = |a: Pt, b: Pt| [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    let (a1, b1, c1) = (mid(p0, p1), mid(p1, p2), mid(p2, p3));
    let (a2, b2) = (mid(a1, b1), mid(b1, c1));
    let m = mid(a2, b2);
    flatten_cubic([p0, a1, a2, m], out, depth + 1);
    flatten_cubic([m, b2, c1, p3], out, depth + 1);
}

/// A subpath flattened to points, the first not repeated at the end of a
/// closed one (`subpathPoints`).
pub fn subpath_points(sub: &Subpath) -> Vec<Pt> {
    let a = &sub.anchors;
    let Some(first) = a.first() else { return Vec::new() };
    let mut pts = vec![[first.x, first.y]];
    let segs = if sub.closed { a.len() } else { a.len() - 1 };
    for i in 0..segs {
        flatten_cubic(segment_controls(&a[i], &a[(i + 1) % a.len()]), &mut pts, 0);
    }
    pts.retain(|p| p[0].is_finite() && p[1].is_finite());
    if sub.closed && pts.len() > 1 {
        let (f, l) = (pts[0], pts[pts.len() - 1]);
        if (f[0] - l[0]).abs() < 1e-9 && (f[1] - l[1]).abs() < 1e-9 {
            pts.pop();
        }
    }
    pts
}

fn signed_area2(ring: &[Pt]) -> f64 {
    let n = ring.len();
    (0..n).map(|i| ring[i][0] * ring[(i + 1) % n][1] - ring[(i + 1) % n][0] * ring[i][1]).sum()
}

/// A subpath as a closed ring (an open one closed by a straight edge), or
/// `None` when it encloses nothing.
pub fn subpath_ring(sub: &Subpath) -> Option<Ring> {
    let mut ring = subpath_points(sub);
    if ring.len() > 1 && ring[0] == ring[ring.len() - 1] {
        ring.pop();
    }
    (ring.len() >= 3 && signed_area2(&ring).abs() > 1e-9).then_some(ring)
}

/// Every ring wound one way, every hole the other, so summed windings
/// count the polygons covering a point.
fn normalized(mp: &MultiPoly) -> MultiPoly {
    mp.iter()
        .map(|poly| {
            poly.iter()
                .enumerate()
                .map(|(k, ring)| {
                    let want = k == 0;
                    let mut r = ring.clone();
                    if (signed_area2(&r) > 0.0) != want {
                        r.reverse();
                    }
                    r
                })
                .collect()
        })
        .collect()
}

fn flat(inputs: &[&MultiPoly]) -> MultiPoly {
    inputs.iter().flat_map(|mp| normalized(mp)).collect()
}

fn overlay(subj: &MultiPoly, clip: &MultiPoly, rule: OverlayRule) -> MultiPoly {
    FloatOverlay::with_subj_and_clip(subj, clip).overlay(rule, Rule::NonZero)
}

/// Everything any input covers.
pub fn union(inputs: &[&MultiPoly]) -> MultiPoly {
    let all = flat(inputs);
    if all.is_empty() {
        return Vec::new();
    }
    FloatOverlay::with_subj(&all).overlay(OverlayRule::Subject, Rule::NonZero)
}

/// Where every input overlaps.
pub fn intersect(inputs: &[&MultiPoly]) -> MultiPoly {
    let Some((first, rest)) = inputs.split_first() else { return Vec::new() };
    let mut acc = normalized(first);
    for mp in rest {
        if acc.is_empty() {
            break;
        }
        acc = overlay(&acc, &normalized(mp), OverlayRule::Intersect);
    }
    acc
}

/// Where an odd number of inputs overlap.
pub fn exclude(inputs: &[&MultiPoly]) -> MultiPoly {
    let all = flat(inputs);
    if all.is_empty() {
        return Vec::new();
    }
    FloatOverlay::with_subj(&all).overlay(OverlayRule::Subject, Rule::EvenOdd)
}

/// `first` less everything in `rest`.
pub fn subtract(first: &MultiPoly, rest: &[&MultiPoly]) -> MultiPoly {
    let cut = union(rest);
    if cut.is_empty() {
        return normalized(first);
    }
    overlay(&normalized(first), &cut, OverlayRule::Difference)
}

/// A shape's area: its subpaths combined by its fill rule (`specArea`).
pub fn spec_area(spec: &PathSpec) -> MultiPoly {
    let rings: Vec<Ring> = onepaint_stroke::corners::geometry_of(spec).iter().filter_map(subpath_ring).collect();
    match rings.len() {
        0 => Vec::new(),
        1 => normalized(&vec![rings]),
        _ => rings.simplify_shape(match spec.fill_rule() {
            FillRule::Nonzero => Rule::NonZero,
            FillRule::Evenodd => Rule::EvenOdd,
        }),
    }
}

/// The summed size of every ring (`area`; holes count too, as there).
pub fn area(mp: &MultiPoly) -> f64 {
    mp.iter().flatten().map(|r| signed_area2(r).abs() / 2.0).sum()
}

/// Is (x, y) inside the region (even-odd over its rings)?
pub fn point_in_region(mp: &MultiPoly, x: f64, y: f64) -> bool {
    mp.iter().any(|poly| {
        let mut inside = false;
        for ring in poly {
            let n = ring.len();
            let mut j = n.wrapping_sub(1);
            for i in 0..n {
                let ([xi, yi], [xj, yj]) = (ring[i], ring[j]);
                let dy = if yj - yi == 0.0 { 1e-12 } else { yj - yi };
                if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / dy + xi {
                    inside = !inside;
                }
                j = i;
            }
        }
        inside
    })
}

/// A result as refitted closed subpaths (outer rings and holes).
pub fn multi_poly_to_subpaths(mp: &MultiPoly) -> Vec<Subpath> {
    mp.iter()
        .flatten()
        .filter(|r| r.len() >= 3)
        .map(|r| refit_closed_ring(r))
        .filter(|a| a.len() >= 3)
        .map(|anchors| Subpath { anchors, closed: true })
        .collect()
}

/// A donor's style on new geometry: no id, no symbol link, even-odd.
pub fn styled(donor: &PathSpec, subpaths: Vec<Subpath>) -> PathSpec {
    // The result is a real outline: the donor's Roughen and Distort are not applied again
    // (its drop shadow stays).
    PathSpec { subpaths, symbol: None, id: None, fill_rule: None, ..onepaint_stroke::effects::without_reshaping(donor) }
}

fn solid(mp: MultiPoly) -> MultiPoly {
    mp.into_iter().filter(|p| p.first().is_some_and(|r| r.len() >= 3)).collect()
}

#[derive(Debug, Default, PartialEq)]
pub struct Combined {
    /// The new shapes in paint order: one for the four shape modes (none
    /// when nothing is left), one per piece for Divide.
    pub specs: Vec<PathSpec>,
    /// Divide got more than `DIVIDE_MAX` shapes.
    pub too_many: bool,
}

/// Run `op` over `specs` (paint order, 0 at the back). Fewer than two
/// shapes with area give nothing.
pub fn pathfinder(specs: &[PathSpec], op: PathfinderOp) -> Combined {
    let areas: Vec<MultiPoly> = specs.iter().map(spec_area).collect();
    let usable: Vec<usize> = (0..specs.len()).filter(|&i| !areas[i].is_empty()).collect();
    if usable.len() < 2 {
        return Combined::default();
    }
    let parts: Vec<&MultiPoly> = usable.iter().map(|&i| &areas[i]).collect();
    let result = match op {
        PathfinderOp::Divide => {
            let Some(mut faces) = shape_faces(specs) else { return Combined { specs: Vec::new(), too_many: true } };
            faces.sort_by_key(|f| f.top);
            let specs = faces
                .into_iter()
                .map(|f| (f.top, multi_poly_to_subpaths(&f.region)))
                .filter(|(_, s)| !s.is_empty())
                .map(|(top, s)| styled(&specs[top], s))
                .collect();
            return Combined { specs, too_many: false };
        }
        PathfinderOp::Union => union(&parts),
        PathfinderOp::Intersect => intersect(&parts),
        PathfinderOp::Exclude => exclude(&parts),
        PathfinderOp::Subtract => subtract(parts[0], &parts[1..]),
    };
    let subpaths = multi_poly_to_subpaths(&solid(result));
    if subpaths.is_empty() {
        return Combined::default();
    }
    let donor = if op == PathfinderOp::Subtract { usable[0] } else { usable[usable.len() - 1] };
    Combined { specs: vec![styled(&specs[donor], subpaths)], too_many: false }
}

/// One piece of overlapping shapes: covered by exactly `subset`.
#[derive(Clone, Debug, PartialEq)]
pub struct ShapeFace {
    /// Indices of the shapes covering it, ascending.
    pub subset: Vec<usize>,
    /// The frontmost of them: the piece's colour.
    pub top: usize,
    /// One polygon, with any holes.
    pub region: MultiPoly,
}

/// Every piece the shapes' outlines make: for each non-empty subset S,
/// (∩S) − (∪ the rest), split into polygons, slivers dropped. `None` when
/// more than `DIVIDE_MAX` shapes have area.
pub fn shape_faces(specs: &[PathSpec]) -> Option<Vec<ShapeFace>> {
    let areas: Vec<MultiPoly> = specs.iter().map(spec_area).collect();
    let usable: Vec<usize> = (0..specs.len()).filter(|&i| !areas[i].is_empty()).collect();
    if usable.len() > DIVIDE_MAX {
        return None;
    }
    let n = usable.len();
    let mut faces = Vec::new();
    for mask in 1u32..(1 << n) {
        let (inside, outside): (Vec<usize>, Vec<usize>) = (0..n).partition(|k| mask & (1 << k) != 0);
        let inside: Vec<usize> = inside.into_iter().map(|k| usable[k]).collect();
        let ins: Vec<&MultiPoly> = inside.iter().map(|&i| &areas[i]).collect();
        let mut region = if ins.len() > 1 { intersect(&ins) } else { normalized(ins[0]) };
        if region.is_empty() {
            continue;
        }
        if !outside.is_empty() {
            let outs: Vec<&MultiPoly> = outside.iter().map(|&k| &areas[usable[k]]).collect();
            region = subtract(&region, &outs);
        }
        let top = inside[inside.len() - 1];
        for poly in region {
            if poly.first().is_some_and(|r| r.len() >= 3) && area(&vec![poly.clone()]) >= SLIVER {
                faces.push(ShapeFace { subset: inside.clone(), top, region: vec![poly] });
            }
        }
    }
    Some(faces)
}

/// Shape Builder: merge the picked faces into one shape (or delete them,
/// `remove`). Every shape they touch keeps what they did not take, in its
/// own style; untouched shapes come back as they were. The merged shape
/// takes the first picked face's style and goes just above the frontmost
/// shape it took from. Returns the new list and the merged shape's index.
pub fn build_shapes(specs: &[PathSpec], faces: &[ShapeFace], picked: &[usize], remove: bool) -> (Vec<PathSpec>, Option<usize>) {
    let mut seen = Vec::new();
    for &k in picked {
        if k < faces.len() && !seen.contains(&k) {
            seen.push(k);
        }
    }
    let chosen: Vec<&ShapeFace> = seen.iter().map(|&k| &faces[k]).collect();
    let Some(first) = chosen.first() else { return (specs.to_vec(), None) };
    let taken = if chosen.len() == 1 { normalized(&first.region) } else { union(&chosen.iter().map(|f| &f.region).collect::<Vec<_>>()) };
    let touched: Vec<usize> = chosen.iter().flat_map(|f| f.subset.iter().copied()).collect();
    let front = touched.iter().copied().max().unwrap_or(0);
    let mut out = Vec::new();
    let mut merged = None;
    for (i, spec) in specs.iter().enumerate() {
        if !touched.contains(&i) {
            out.push(spec.clone());
        } else {
            let rest: MultiPoly = subtract(&spec_area(spec), &[&taken])
                .into_iter()
                .filter(|p| p.first().is_some_and(|r| r.len() >= 3) && area(&vec![p.clone()]) >= SLIVER)
                .collect();
            let subpaths = multi_poly_to_subpaths(&rest);
            if !subpaths.is_empty() {
                out.push(styled(spec, subpaths));
            }
        }
        if i == front && !remove {
            let subpaths = multi_poly_to_subpaths(&taken);
            if !subpaths.is_empty() {
                out.push(styled(&specs[first.top], subpaths));
                merged = Some(out.len() - 1);
            }
        }
    }
    (out, merged)
}

#[cfg(test)]
mod tests {
    //! Ported from `pathfinder.test.ts`.
    use super::*;
    use onepaint_stroke::bezier::{AnchorKind, PathAnchor, PathFill};
    use onepaint_stroke::shape::KAPPA;

    const RED: [f32; 3] = [1.0, 0.0, 0.0];
    const BLUE: [f32; 3] = [0.0, 0.0, 1.0];

    fn poly(pts: &[Pt], color: [f32; 3]) -> PathSpec {
        PathSpec {
            subpaths: vec![Subpath { anchors: pts.iter().map(|p| PathAnchor::corner(p[0], p[1])).collect(), closed: true }],
            fill: Some(PathFill { color, opacity: 1.0, ..Default::default() }),
            ..Default::default()
        }
    }

    fn sq(x: f64, y: f64, s: f64, color: [f32; 3]) -> PathSpec {
        poly(&[[x, y], [x + s, y], [x + s, y + s], [x, y + s]], color)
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
            ..Default::default()
        }
    }

    /// The area a shape fills (holes subtracted).
    fn filled(spec: &PathSpec) -> f64 {
        spec_area(spec)
            .iter()
            .map(|p| p.iter().enumerate().map(|(k, r)| signed_area2(r).abs() / 2.0 * if k == 0 { 1.0 } else { -1.0 }).sum::<f64>())
            .sum()
    }

    fn close(got: f64, want: f64) {
        assert!((got - want).abs() < 1e-4, "{got} vs {want}");
    }

    #[test]
    fn unite_minus_front_intersect_and_exclude() {
        let (a, b) = (sq(0.0, 0.0, 20.0, RED), sq(10.0, 0.0, 20.0, BLUE));
        let ab = [a, b];
        let one = |op| {
            let r = pathfinder(&ab, op);
            assert_eq!(r.specs.len(), 1, "{op:?}");
            r.specs.into_iter().next().unwrap_or_default()
        };
        let u = one(PathfinderOp::Union);
        close(filled(&u), 600.0);
        assert_eq!(u.fill.as_ref().map(|f| f.color), Some(BLUE));
        let m = one(PathfinderOp::Subtract);
        close(filled(&m), 200.0);
        assert_eq!(m.fill.as_ref().map(|f| f.color), Some(RED));
        close(filled(&one(PathfinderOp::Intersect)), 200.0);
        close(filled(&one(PathfinderOp::Exclude)), 400.0);
    }

    #[test]
    fn a_rectangle_refits_to_its_corners() {
        let r = pathfinder(&[sq(0.0, 0.0, 20.0, RED), sq(10.0, 0.0, 20.0, BLUE)], PathfinderOp::Union);
        let a = &r.specs[0].subpaths[0].anchors;
        assert_eq!(a.len(), 4);
        assert!(a.iter().all(|a| a.kind == AnchorKind::Corner && a.out_x.is_none()));
    }

    #[test]
    fn a_hole_stays_a_hole() {
        let r = pathfinder(&[sq(0.0, 0.0, 100.0, RED), sq(40.0, 40.0, 20.0, BLUE)], PathfinderOp::Subtract);
        assert_eq!(r.specs[0].subpaths.len(), 2);
        close(filled(&r.specs[0]), 9600.0);
    }

    #[test]
    fn curves_survive() {
        let r = pathfinder(&[circle(100.0), sq(0.0, -200.0, 200.0, BLUE)], PathfinderOp::Subtract);
        let a = &r.specs[0].subpaths[0].anchors;
        assert!(a.len() < 12, "{}", a.len());
        assert!(a.iter().any(|a| a.kind == AnchorKind::Smooth));
        let off: Vec<_> = a.iter().filter(|a| (a.x.hypot(a.y) - 100.0).abs() >= 1.0).collect();
        assert_eq!(off.len(), 1, "only the centre is off the rim");
    }

    #[test]
    fn apart_shapes_intersect_to_nothing_and_one_is_not_enough() {
        let r = pathfinder(&[sq(0.0, 0.0, 10.0, RED), sq(50.0, 0.0, 10.0, BLUE)], PathfinderOp::Intersect);
        assert!(r.specs.is_empty());
        assert!(pathfinder(&[sq(0.0, 0.0, 10.0, RED)], PathfinderOp::Union).specs.is_empty());
    }

    #[test]
    fn divide_makes_three_pieces() {
        let r = pathfinder(&[sq(0.0, 0.0, 20.0, RED), sq(10.0, 0.0, 20.0, BLUE)], PathfinderOp::Divide);
        assert_eq!(r.specs.len(), 3);
        let colours: Vec<_> = r.specs.iter().map(|s| s.fill.as_ref().map(|f| f.color)).collect();
        assert_eq!(colours.iter().filter(|c| **c == Some(RED)).count(), 1);
        close(r.specs.iter().map(filled).sum(), 600.0);
    }

    #[test]
    fn rings_close_open_paths_and_drop_lines() {
        let open = Subpath {
            anchors: vec![PathAnchor::corner(0.0, 0.0), PathAnchor::corner(10.0, 0.0), PathAnchor::corner(10.0, 10.0)],
            closed: false,
        };
        assert_eq!(subpath_ring(&open).map(|r| r.len()), Some(3));
        let line = Subpath { anchors: vec![PathAnchor::corner(0.0, 0.0), PathAnchor::corner(10.0, 0.0)], closed: false };
        assert!(subpath_ring(&line).is_none());
    }

    #[test]
    fn shape_builder_merges_and_deletes_faces() {
        let (a, b) = (sq(0.0, 0.0, 20.0, RED), sq(10.0, 0.0, 20.0, BLUE));
        let specs = [a, b];
        let faces = shape_faces(&specs).unwrap_or_default();
        let mut subsets: Vec<String> = faces.iter().map(|f| f.subset.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",")).collect();
        subsets.sort();
        assert_eq!(subsets, ["0", "0,1", "1"]);
        let lens = faces.iter().position(|f| f.subset.len() == 2).unwrap_or(0);
        assert!(point_in_region(&faces[lens].region, 15.0, 10.0));
        assert!(!point_in_region(&faces[lens].region, 5.0, 10.0));
        let only0 = faces.iter().position(|f| f.subset == [0]).unwrap_or(0);

        let (out, merged) = build_shapes(&specs, &faces, &[only0, lens], false);
        assert_eq!(out.len(), 2);
        assert_eq!(merged, Some(1));
        assert_eq!(out[1].fill.as_ref().map(|f| f.color), Some(RED));
        close(filled(&out[1]), 400.0);
        assert_eq!(out[0].fill.as_ref().map(|f| f.color), Some(BLUE));
        close(filled(&out[0]), 200.0);

        let (out, merged) = build_shapes(&specs, &faces, &[lens], true);
        assert_eq!(merged, None);
        let areas: Vec<f64> = out.iter().map(filled).collect();
        assert_eq!(areas.len(), 2);
        areas.iter().for_each(|&a| close(a, 200.0));

        let far = sq(100.0, 100.0, 5.0, RED);
        let with_far = [specs[0].clone(), specs[1].clone(), far.clone()];
        let faces = shape_faces(&with_far).unwrap_or_default();
        let lens = faces.iter().position(|f| f.subset == [0, 1]).unwrap_or(0);
        let (out, _) = build_shapes(&with_far, &faces, &[lens], false);
        assert_eq!(out.last(), Some(&far));
    }

    #[test]
    fn non_zero_shapes() {
        let ring = |x: f64, y: f64, s: f64, ccw: bool| {
            let mut pts = [[x, y], [x + s, y], [x + s, y + s], [x, y + s]];
            if ccw {
                pts.reverse();
            }
            Subpath { anchors: pts.iter().map(|p| PathAnchor::corner(p[0], p[1])).collect(), closed: true }
        };
        let spec = |subs: Vec<Subpath>, rule| PathSpec { subpaths: subs, fill_rule: rule, ..Default::default() };
        let nz = Some(FillRule::Nonzero);
        // Same-wound overlap: non-zero keeps it filled, even-odd cuts it.
        close(filled(&spec(vec![ring(0.0, 0.0, 20.0, false), ring(10.0, 0.0, 20.0, false)], nz)), 600.0);
        close(filled(&spec(vec![ring(0.0, 0.0, 20.0, false), ring(10.0, 0.0, 20.0, false)], None)), 400.0);
        // A counter-wound inner contour is a hole; a same-wound one is not.
        close(filled(&spec(vec![ring(0.0, 0.0, 30.0, false), ring(10.0, 10.0, 10.0, true)], nz)), 800.0);
        close(filled(&spec(vec![ring(0.0, 0.0, 30.0, false), ring(10.0, 10.0, 10.0, false)], nz)), 900.0);
        close(filled(&spec(vec![ring(0.0, 0.0, 30.0, false), ring(10.0, 10.0, 10.0, false)], None)), 800.0);
        // An island inside a hole.
        let glyph = spec(vec![ring(0.0, 0.0, 30.0, false), ring(10.0, 10.0, 10.0, true), ring(12.0, 12.0, 6.0, false)], nz);
        close(filled(&glyph), 900.0 - 100.0 + 36.0);
        assert!(point_in_region(&spec_area(&glyph), 15.0, 15.0));
        assert!(!point_in_region(&spec_area(&glyph), 11.0, 11.0));
        let r = pathfinder(&[glyph, sq(0.0, 30.0, 10.0, RED)], PathfinderOp::Union);
        assert!((filled(&r.specs[0]) - 936.0).abs() < 0.5);
    }
}
