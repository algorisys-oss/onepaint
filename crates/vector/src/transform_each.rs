//! Transform Each (happypaint v0.252.0, `transform-each.ts`; Illustrator's
//! Object ▸ Transform ▸ Transform Each): every selected object (a shape, or
//! a whole group) is scaled, moved, rotated and reflected about its *own*
//! reference point, the point of its own box the 3×3 grid names, instead
//! of about the selection's box. With Random each object gets its own
//! amount between none and the value given.

use onepaint_stroke::bezier::{Affine, PathSpec, affine, bounds};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TransformEachOptions {
    /// Percent (100 = unchanged).
    pub scale_x: f64,
    pub scale_y: f64,
    /// Document px.
    pub move_x: f64,
    pub move_y: f64,
    /// Degrees, clockwise on screen (y down).
    pub angle: f64,
    pub reflect_x: bool,
    pub reflect_y: bool,
    /// Reference point within each object's box: 0 = left / top, 1 = right / bottom.
    pub fx: f64,
    pub fy: f64,
    pub random: bool,
}

impl Default for TransformEachOptions {
    fn default() -> Self {
        Self {
            scale_x: 100.0,
            scale_y: 100.0,
            move_x: 0.0,
            move_y: 0.0,
            angle: 0.0,
            reflect_x: false,
            reflect_y: false,
            fx: 0.5,
            fy: 0.5,
            random: false,
        }
    }
}

impl TransformEachOptions {
    /// Whether the options change nothing (`isIdentity`).
    pub fn is_identity(&self) -> bool {
        self.scale_x == 100.0
            && self.scale_y == 100.0
            && self.move_x == 0.0
            && self.move_y == 0.0
            && self.angle == 0.0
            && !self.reflect_x
            && !self.reflect_y
    }
}

/// The map for one object whose reference point is (`px`, `py`): scale and
/// reflect, then rotate, about that point, then move. `t` in [0, 1] is the
/// Random amount (1 = the full values).
pub fn each_matrix(o: &TransformEachOptions, px: f64, py: f64, t: f64) -> Affine {
    let flip = |on: bool| if on { -1.0 } else { 1.0 };
    let sx = (1.0 + (o.scale_x / 100.0 - 1.0) * t) * flip(o.reflect_x);
    let sy = (1.0 + (o.scale_y / 100.0 - 1.0) * t) * flip(o.reflect_y);
    let (sin, cos) = (o.angle * t).to_radians().sin_cos();
    let to_origin = Affine { e: -px, f: -py, ..Affine::default() };
    let scale = Affine { a: sx, d: sy, ..Affine::default() };
    let rot = Affine { a: cos, b: sin, c: -sin, d: cos, e: 0.0, f: 0.0 };
    let back = Affine { e: px + o.move_x * t, f: py + o.move_y * t, ..Affine::default() };
    back.then_after(&rot.then_after(&scale.then_after(&to_origin)))
}

/// Each unit (indices into `specs` that move together: a shape, or a
/// group's shapes) transformed about its own reference point: the new
/// specs by index. `rand` gives each unit's Random amount; a unit with no
/// geometry is left out.
pub fn transform_each(
    specs: &[PathSpec],
    units: &[Vec<usize>],
    o: &TransformEachOptions,
    rand: &mut dyn FnMut() -> f64,
) -> BTreeMap<usize, PathSpec> {
    let mut out = BTreeMap::new();
    for unit in units {
        let members: Vec<PathSpec> = unit.iter().filter_map(|&i| specs.get(i).cloned()).collect();
        let Some([x, y, w, h]) = bounds(&members) else { continue };
        let t = if o.random { rand() } else { 1.0 };
        let m = each_matrix(o, x + w * o.fx, y + h * o.fy, t);
        for &i in unit {
            if let Some(s) = specs.get(i) {
                out.insert(i, affine(s, &m));
            }
        }
    }
    out
}
