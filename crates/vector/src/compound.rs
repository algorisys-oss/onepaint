//! Compound paths (happypaint `engine/vector/compound.ts`): several shapes'
//! subpaths in one shape (a donut, an outlined "o"), and back.

use onepaint_stroke::bezier::{PathSpec, Pt, Subpath, flatten_subpath};

/// One shape from `specs` (bottom first): every subpath in stacking order,
/// styled like the topmost one and keeping its id (so its place and group),
/// filled even-odd so overlaps become holes. `None` with fewer than two.
pub fn make_compound(specs: &[PathSpec]) -> Option<PathSpec> {
    let top = specs.last().filter(|_| specs.len() >= 2)?;
    Some(PathSpec {
        subpaths: specs.iter().flat_map(|s| s.subpaths.iter().cloned()).collect(),
        fill_rule: None,
        symbol: None,
        ..top.clone()
    })
}

fn inside(p: Pt, poly: &[Pt]) -> bool {
    let mut c = false;
    let n = poly.len();
    let mut j = n.wrapping_sub(1);
    for i in 0..n {
        let (a, b) = (poly[i], poly[j]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            c = !c;
        }
        j = i;
    }
    c
}

/// The shape split into its outer contours, each with the holes directly
/// inside it (a contour inside an odd number of others is a hole of the
/// innermost one around it); open subpaths are pieces of their own. Every
/// piece keeps the style and fill rule; the first keeps the id. `None` when
/// there is only one piece.
pub fn release_compound(spec: &PathSpec) -> Option<Vec<PathSpec>> {
    if spec.subpaths.len() < 2 {
        return None;
    }
    let polys: Vec<Option<Vec<Pt>>> =
        spec.subpaths.iter().map(|s| (s.closed && s.anchors.len() >= 3).then(|| flatten_subpath(s, 2.0))).collect();
    let parents: Vec<Vec<usize>> = polys
        .iter()
        .enumerate()
        .map(|(k, c)| match c.as_ref().and_then(|p| p.first()) {
            Some(&probe) => polys
                .iter()
                .enumerate()
                .filter(|(o, op)| *o != k && op.as_ref().is_some_and(|op| inside(probe, op)))
                .map(|(o, _)| o)
                .collect(),
            None => Vec::new(),
        })
        .collect();
    let depth: Vec<usize> = parents.iter().map(Vec::len).collect();
    let mut pieces: Vec<Vec<Subpath>> = Vec::new();
    let mut piece_of: Vec<Option<usize>> = vec![None; polys.len()];
    let outer = |k: usize| polys[k].is_none() || depth[k].is_multiple_of(2);
    for k in (0..polys.len()).filter(|&k| outer(k)) {
        piece_of[k] = Some(pieces.len());
        pieces.push(vec![spec.subpaths[k].clone()]);
    }
    for k in (0..polys.len()).filter(|&k| !outer(k)) {
        let owner = parents[k].iter().copied().find(|&p| depth[p] + 1 == depth[k]).and_then(|p| piece_of[p]);
        match owner {
            Some(o) => pieces[o].push(spec.subpaths[k].clone()),
            None => {
                piece_of[k] = Some(pieces.len());
                pieces.push(vec![spec.subpaths[k].clone()]);
            }
        }
    }
    if pieces.len() < 2 {
        return None;
    }
    Some(
        pieces
            .into_iter()
            .enumerate()
            .map(|(k, subpaths)| PathSpec { subpaths, symbol: None, id: if k == 0 { spec.id.clone() } else { None }, ..spec.clone() })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    //! Ported from `compound.test.ts`.
    use super::*;
    use onepaint_stroke::bezier::{FillRule, PathAnchor, PathFill};

    fn ring(x: f64, y: f64, s: f64) -> Subpath {
        let pts = [[x, y], [x + s, y], [x + s, y + s], [x, y + s]];
        Subpath { anchors: pts.iter().map(|p| PathAnchor::corner(p[0], p[1])).collect(), closed: true }
    }

    fn spec(subpaths: Vec<Subpath>, color: [f32; 3], id: Option<&str>) -> PathSpec {
        PathSpec {
            subpaths,
            fill: Some(PathFill { color, opacity: 1.0, ..Default::default() }),
            id: id.map(String::from),
            ..Default::default()
        }
    }

    #[test]
    fn all_subpaths_in_order_the_topmost_style_and_id_even_odd() {
        let a = PathSpec { fill_rule: Some(FillRule::Nonzero), ..spec(vec![ring(0.0, 0.0, 10.0)], [1.0, 0.0, 0.0], Some("a")) };
        let b = PathSpec { fill_rule: Some(FillRule::Nonzero), ..spec(vec![ring(5.0, 5.0, 10.0)], [0.0, 0.0, 1.0], Some("b")) };
        let c = make_compound(&[a.clone(), b]).unwrap_or_default();
        assert_eq!(c.id.as_deref(), Some("b"));
        assert_eq!(c.fill.as_ref().map(|f| f.color), Some([0.0, 0.0, 1.0]));
        assert_eq!(c.subpaths.len(), 2);
        assert_eq!((c.subpaths[0].anchors[0].x, c.subpaths[0].anchors[0].y), (0.0, 0.0));
        assert_eq!(c.fill_rule, None);
        assert!(make_compound(&[a]).is_none());
    }

    #[test]
    fn a_donut_and_a_square_release_to_two_shapes() {
        let s = spec(vec![ring(0.0, 0.0, 100.0), ring(200.0, 0.0, 50.0), ring(25.0, 25.0, 50.0)], [0.0, 1.0, 0.0], Some("d"));
        let out = release_compound(&s).unwrap_or_default();
        assert_eq!(out.len(), 2);
        assert_eq!((out[0].id.as_deref(), out[0].subpaths.len()), (Some("d"), 2));
        assert_eq!((out[1].id.as_deref(), out[1].subpaths.len()), (None, 1));
        assert_eq!(out[1].fill.as_ref().map(|f| f.color), Some([0.0, 1.0, 0.0]));
    }

    #[test]
    fn an_island_inside_a_hole_is_its_own_shape() {
        let s = spec(vec![ring(0.0, 0.0, 100.0), ring(20.0, 20.0, 60.0), ring(40.0, 40.0, 20.0)], [0.0; 3], None);
        let counts: Vec<usize> = release_compound(&s).unwrap_or_default().iter().map(|p| p.subpaths.len()).collect();
        assert_eq!(counts, [2, 1]);
    }

    #[test]
    fn one_piece_has_nothing_to_release() {
        assert!(release_compound(&spec(vec![ring(0.0, 0.0, 100.0), ring(25.0, 25.0, 50.0)], [0.0; 3], None)).is_none());
        assert!(release_compound(&spec(vec![ring(0.0, 0.0, 100.0)], [0.0; 3], None)).is_none());
    }
}
