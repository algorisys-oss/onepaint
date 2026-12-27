//! The vector-only shapes (happypaint v0.259.1, `shape-extra.ts`): Arc,
//! Spiral and Rectangular Grid, each built straight from a drag as editable
//! path geometry. None has a paint-layer form.
//!
//! - Arc: a quarter ellipse from the press to the cursor, one cubic with
//!   κ·radius handles. Shift makes it a quarter circle.
//! - Spiral: centred on the press, its outer end under the cursor, winding
//!   inwards clockwise in quarter turns; each quarter's radius is `decay` of
//!   the one before. Shift turns it in 45° steps.
//! - Grid: a rectangle (Alt from the centre, Shift square) split into columns
//!   and rows: one object of the frame and the inner lines.

use onepaint_stroke::bezier::{AnchorKind, PathAnchor, Pt, Subpath};
use onepaint_stroke::shape::ShapeKind;
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4};
use std::ops::RangeInclusive;

pub const SPIRAL_SEGMENTS: RangeInclusive<u32> = 2..=40;
/// Each quarter turn's radius as a fraction of the one before.
pub const SPIRAL_DECAY: RangeInclusive<f64> = 0.05..=0.95;
pub const GRID_DIV: RangeInclusive<u32> = 1..=50;

/// A drag shorter than this (doc px) is a tap.
const MIN_DRAG: f64 = 2.0;
/// Handle length for a quarter circle.
const KAPPA: f64 = 0.552_284_749_830_793_6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExtraOpts {
    /// Shift.
    pub constrain: bool,
    /// Alt.
    pub from_centre: bool,
    pub spiral_segments: u32,
    pub spiral_decay: f64,
    pub grid_cols: u32,
    pub grid_rows: u32,
}

impl Default for ExtraOpts {
    fn default() -> Self {
        Self { constrain: false, from_centre: false, spiral_segments: 10, spiral_decay: 0.8, grid_cols: 5, grid_rows: 5 }
    }
}

/// `(dx, dy)` with equal sides, each keeping its direction.
fn square(dx: f64, dy: f64) -> (f64, f64) {
    let s = dx.abs().max(dy.abs());
    (if dx < 0.0 { -s } else { s }, if dy < 0.0 { -s } else { s })
}

fn arc(a: Pt, dx: f64, dy: f64) -> Subpath {
    // Centred on (a.x, a.y + dy): the outline leaves the press level and
    // arrives at the cursor upright.
    let mut from = PathAnchor::corner(a[0], a[1]);
    (from.out_x, from.out_y) = (Some(KAPPA * dx), Some(0.0));
    let mut to = PathAnchor::corner(a[0] + dx, a[1] + dy);
    (to.in_x, to.in_y) = (Some(0.0), Some(-KAPPA * dy));
    Subpath { closed: false, anchors: vec![from, to] }
}

fn spiral(c: Pt, dx: f64, dy: f64, o: &ExtraOpts) -> Subpath {
    let radius = dx.hypot(dy);
    let mut rot = dy.atan2(dx);
    if o.constrain {
        rot = (rot / FRAC_PI_4).round() * FRAC_PI_4;
    }
    let n = o.spiral_segments.clamp(*SPIRAL_SEGMENTS.start(), *SPIRAL_SEGMENTS.end());
    let decay = if o.spiral_decay.is_finite() {
        o.spiral_decay.clamp(*SPIRAL_DECAY.start(), *SPIRAL_DECAY.end())
    } else {
        ExtraOpts::default().spiral_decay
    };
    let anchors = (0..=n)
        .map(|i| {
            let r = radius * decay.powi(i as i32);
            // y points down: +90° is a clockwise quarter.
            let (sin, cos) = (rot + f64::from(i) * FRAC_PI_2).sin_cos();
            let h = KAPPA * r;
            let mut a = PathAnchor::corner(c[0] + r * cos, c[1] + r * sin);
            if i > 0 {
                (a.in_x, a.in_y) = (Some(sin * h), Some(-cos * h));
            }
            if i < n {
                (a.out_x, a.out_y) = (Some(-sin * h), Some(cos * h));
            }
            if i > 0 && i < n {
                a.kind = AnchorKind::Smooth;
            }
            a
        })
        .collect();
    Subpath { closed: false, anchors }
}

fn grid(a: Pt, dx: f64, dy: f64, o: &ExtraOpts) -> Vec<Subpath> {
    let from = if o.from_centre { [a[0] - dx, a[1] - dy] } else { a };
    let to = [a[0] + dx, a[1] + dy];
    let (left, right) = (from[0].min(to[0]), from[0].max(to[0]));
    let (top, bottom) = (from[1].min(to[1]), from[1].max(to[1]));
    let c = PathAnchor::corner;
    let clamp = |n: u32| n.clamp(*GRID_DIV.start(), *GRID_DIV.end());
    let (cols, rows) = (clamp(o.grid_cols), clamp(o.grid_rows));
    let frame = Subpath { closed: true, anchors: vec![c(left, top), c(right, top), c(right, bottom), c(left, bottom)] };
    let line = |p: PathAnchor, q: PathAnchor| Subpath { closed: false, anchors: vec![p, q] };
    let down = (1..cols).map(|i| left + (right - left) * f64::from(i) / f64::from(cols)).map(|x| line(c(x, top), c(x, bottom)));
    let across = (1..rows).map(|j| top + (bottom - top) * f64::from(j) / f64::from(rows)).map(|y| line(c(left, y), c(right, y)));
    std::iter::once(frame).chain(down).chain(across).collect()
}

/// The subpaths for a drag from `a` (press) to `b` (cursor), or `None` when
/// it is too short (or a side of an arc or a grid is flat), or `kind` is not
/// one of these shapes.
pub fn extra_shape_paths(kind: ShapeKind, a: Pt, b: Pt, o: &ExtraOpts) -> Option<Vec<Subpath>> {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    if !kind.is_extra() || dx.hypot(dy) < MIN_DRAG {
        return None;
    }
    if kind == ShapeKind::Spiral {
        return Some(vec![spiral(a, dx, dy, o)]);
    }
    if !o.constrain && (dx.abs() < 1.0 || dy.abs() < 1.0) {
        return None;
    }
    let (dx, dy) = if o.constrain { square(dx, dy) } else { (dx, dy) };
    Some(if kind == ShapeKind::Arc { vec![arc(a, dx, dy)] } else { grid(a, dx, dy, o) })
}
