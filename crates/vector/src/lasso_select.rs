//! The vector toolbox's Lasso (happypaint v0.259.1, `lasso-select.ts`):
//! draw round shapes to select them. A shape is picked when any part of its
//! outline lies inside the drawn loop (which closes itself); a loop drawn
//! wholly inside a big closed shape picks it too.

use crate::select::inside;
use onepaint_stroke::bezier::{FillRule, PathSpec, Pt, flatten_subpath};

/// The indexes of `specs` the loop takes. Fewer than 3 points: none.
pub fn objects_in_lasso(specs: &[PathSpec], poly: &[Pt]) -> Vec<usize> {
    if poly.len() < 3 {
        return Vec::new();
    }
    let ring = [poly.to_vec()];
    let taken = |spec: &PathSpec| {
        spec.subpaths.iter().any(|sub| {
            let pts = flatten_subpath(sub, 4.0);
            // A loop inside a closed shape touches no outline point.
            pts.iter().any(|p| inside(*p, &ring, FillRule::Evenodd))
                || sub.closed && pts.len() >= 3 && inside(poly[0], &[pts], FillRule::Evenodd)
        })
    };
    specs.iter().enumerate().filter(|(_, s)| taken(s)).map(|(i, _)| i).collect()
}
