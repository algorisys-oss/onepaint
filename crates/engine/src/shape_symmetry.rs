//! Symmetry on vector layers (happypaint v0.264.0): with the symmetry guides
//! on, a new shape is added with its mirrored or turned copies.

use crate::{EngineError, Session};
use onepaint_brush::symmetry::SymTransform;
use onepaint_doc::Node;
use onepaint_stroke::bezier::{Affine, PathSpec, affine};

fn map_of(t: &SymTransform) -> Affine {
    Affine { a: t.m00, b: t.m10, c: t.m01, d: t.m11, e: t.cx - t.m00 * t.cx - t.m01 * t.cy, f: t.cy - t.m10 * t.cx - t.m11 * t.cy }
}

impl Session {
    /// The maps from a new shape to its copies; none with symmetry off. They
    /// are relative to the first transform, so the shape stays where it was
    /// drawn and a tilted radial gives the set a brush stroke would.
    pub fn shape_symmetry(&self) -> Vec<Affine> {
        let maps: Vec<Affine> = self.symmetry_transforms().iter().map(map_of).collect();
        let Some(back) = maps.first().and_then(Affine::inverse) else { return Vec::new() };
        maps[1..].iter().map(|m| m.then_after(&back)).collect()
    }

    /// A new shape, then its symmetry copies.
    pub fn with_symmetry(&self, spec: PathSpec) -> Vec<PathSpec> {
        let copies: Vec<PathSpec> = self.shape_symmetry().iter().map(|m| affine(&spec, m)).collect();
        std::iter::once(spec).chain(copies).collect()
    }

    /// A finished Pen path, with its symmetry copies: on the active vector
    /// layer, else on a new one. One undo step.
    pub(crate) fn draw_path(&mut self, spec: PathSpec) -> Result<(), EngineError> {
        let id = self.active.clone();
        let made = self.with_symmetry(spec);
        if self.is_path_layer(&id) {
            self.add_path_objects(&id, made)
        } else {
            let layer = self.new_path_layer(&made);
            self.insert_above_active(Node::Layer(layer))
        }
    }
}
