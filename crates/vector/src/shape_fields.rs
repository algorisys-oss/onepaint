//! The Properties panel's typed X, Y, W, H and angle for the selected shapes
//! (happypaint v0.260.0, `shape-fields.ts`). Shapes keep no rotation of their
//! own, so the fields read the selection's box about a reference point; the
//! angle is a turn to apply (clockwise on screen) and reads 0 again after.

use crate::select::Box2;
use crate::transform_tools::about;
use onepaint_stroke::bezier::{Affine, Pt};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeField {
    X,
    Y,
    W,
    H,
    Angle,
}

/// Smallest size a typed W or H can make, in px.
pub const SHAPE_FIELD_MIN: f64 = 0.01;

/// The reference point of `b`; `r` is its place in the box, 0 to 1 each way.
pub fn ref_point_of(b: Box2, r: Pt) -> Pt {
    [b[0] + r[0] * b[2], b[1] + r[1] * b[3]]
}

/// What `key` shows for `b`.
pub fn read_shape_field(b: Box2, r: Pt, key: ShapeField) -> f64 {
    match key {
        ShapeField::X => ref_point_of(b, r)[0],
        ShapeField::Y => ref_point_of(b, r)[1],
        ShapeField::W => b[2],
        ShapeField::H => b[3],
        ShapeField::Angle => 0.0,
    }
}

/// The map that makes `key` read `value`, or `None` when nothing would change
/// or the value cannot apply (a W on a zero-width line). `uniform` makes a W
/// or H edit scale the other side by the same factor.
pub fn shape_field_map(b: Box2, r: Pt, key: ShapeField, value: f64, uniform: bool) -> Option<Affine> {
    if !value.is_finite() {
        return None;
    }
    let p = ref_point_of(b, r);
    let moved = |dx: f64, dy: f64| (dx.abs() >= 1e-9 || dy.abs() >= 1e-9).then_some(Affine { e: dx, f: dy, ..Default::default() });
    match key {
        ShapeField::X => moved(value - p[0], 0.0),
        ShapeField::Y => moved(0.0, value - p[1]),
        ShapeField::W | ShapeField::H => {
            let wide = key == ShapeField::W;
            let size = if wide { b[2] } else { b[3] };
            if size <= 1e-9 {
                return None;
            }
            let s = value.max(SHAPE_FIELD_MIN) / size;
            if (s - 1.0).abs() < 1e-9 {
                return None;
            }
            Some(about(p, if wide || uniform { s } else { 1.0 }, 0.0, 0.0, if !wide || uniform { s } else { 1.0 }))
        }
        ShapeField::Angle => {
            let rad = value.to_radians();
            if rad.abs() < 1e-9 {
                return None;
            }
            let (sin, cos) = rad.sin_cos();
            Some(about(p, cos, sin, -sin, cos))
        }
    }
}
