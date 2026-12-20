//! Image Trace's engine side (happypaint v0.249.0, `layerStraightPixels`
//! and `placeTrace`): a paint layer's pixels out, traced shapes in on a
//! new vector layer.

use super::*;
use onepaint_stroke::bezier::PathSpec;

impl Session {
    /// Can `id` be traced: a plain paint layer (not a group, text, vector or
    /// adjustment layer)?
    pub fn is_traceable_layer(&self, id: &str) -> bool {
        self.doc.layer(id).is_some_and(|l| l.adjustment.is_none()) && !self.is_path_layer(id) && !self.is_text_layer(id)
    }

    /// A paint layer's own pixels (no mask, filters or styles) as straight
    /// sRGB RGBA8, document size, top row first: Image Trace's source.
    /// `None` when the layer can't be traced.
    pub fn layer_straight_srgb8(&self, id: &str) -> Option<(Vec<u8>, usize, usize)> {
        if !self.is_traceable_layer(id) {
            return None;
        }
        let l = self.doc.layer(id)?;
        let (w, h) = (self.doc.width, self.doc.height);
        let px = l.pixels.read_rect(Rect { x: 0, y: 0, w: w as i32, h: h as i32 });
        Some((onepaint_formats::flatten_to_srgb8_in(&px, self.doc.space()), w as usize, h as usize))
    }

    /// `specs` on a new vector layer "<name> (traced)" just above `source`,
    /// which becomes active; one undo step. The source is left as it was.
    pub(crate) fn trace_to_layer(&mut self, source: &str, mut specs: Vec<PathSpec>) -> Result<(), EngineError> {
        let name = self.doc.layer(source).map(|l| format!("{} (traced)", l.name)).ok_or_else(|| EngineError::NoSuchLayer(source.into()))?;
        if specs.is_empty() {
            return Err(EngineError::Invalid("nothing traced".into()));
        }
        onepaint_vector::tree::ensure_shape_ids(&mut specs);
        self.history.begin_transaction();
        let r = self.execute(Command::SetActiveLayer { id: source.into() }).map(|_| ()).and_then(|()| {
            self.create_vector_layer(Some(name))?;
            let id = self.active.clone();
            self.set_path_objects(&id, specs, None, false)
        });
        self.history.end_transaction();
        r
    }
}
