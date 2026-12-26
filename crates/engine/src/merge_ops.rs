//! Merge Down for object layers (happypaint v0.255.2): two plain vector
//! layers keep their shapes; any other merge makes pixels, and
//! [`Session::merge_note`] says so.

use super::*;
use onepaint_vector::merge::merge_vector_specs;

fn has_list(l: &Layer, key: &str) -> bool {
    l.extra.get(key).and_then(serde_json::Value::as_array).is_some_and(|a| !a.is_empty())
}

/// Both are vector layers that draw plainly, so the merged shapes look
/// exactly as the two layers did (`canMergeAsVectors`).
pub(crate) fn can_merge_as_vectors(upper: &Layer, lower: &Layer) -> bool {
    let plain = |l: &Layer| {
        l.extra.contains_key("paths")
            && !has_list(l, "texts")
            && l.adjustment.is_none()
            && l.visible
            && l.opacity >= 1.0
            && l.blend_mode == BlendMode::Normal
            && !l.clipped
            && !l.inherit_alpha
            && l.mask.is_none()
            && l.vector_mask().is_none()
            && l.blend_if().is_none()
            && l.knockout().is_none()
            && l.styles().is_none()
            && l.height.is_none()
            && l.chunks.is_empty()
            && !has_list(l, "filters")
            && l.extra.get("metallic").and_then(serde_json::Value::as_f64).unwrap_or(0.0) == 0.0
    };
    plain(upper) && plain(lower)
}

impl Session {
    /// What Merge Down of `id` will do to text, vector and adjustment
    /// layers, to tell the user (`mergeNotice`); `None` when there is
    /// nothing to say.
    pub fn merge_note(&self, id: &str) -> Option<&'static str> {
        let path = self.doc.path_of(id)?;
        let mut below = path.clone();
        *below.last_mut()? = path.last()?.checked_sub(1)?;
        let (upper, below) = (self.doc.node_at(&path)?.as_layer()?, self.doc.node_at(&below)?.as_layer()?);
        if below.adjustment.is_some() {
            return None;
        }
        if can_merge_as_vectors(upper, below) {
            return Some("Merged: the shapes stay editable");
        }
        if upper.adjustment.is_some() {
            return Some("Adjustment baked into the layer below");
        }
        let text = has_list(upper, "texts") || has_list(below, "texts");
        let vector = [upper, below].iter().any(|l| l.extra.contains_key("paths") && !has_list(l, "texts"));
        match (text, vector) {
            (true, true) => Some("Text and vector layers rasterized on merge"),
            (true, false) => Some("Text layer rasterized on merge"),
            (false, true) => Some("Vector layer rasterized on merge"),
            (false, false) => None,
        }
    }

    /// The lower layer takes the upper one's shapes on top of its own, and
    /// type on a path linked to an upper shape follows it. One undo step.
    pub(crate) fn merge_vector_layers(&mut self, upper: &Layer, lower: &Layer) -> Result<(), EngineError> {
        let tree = |l: &Layer| onepaint_vector::tree::parse_tree(l.extra.get("vectorTree"));
        let merged = merge_vector_specs(
            (&path_ops::read_paths(lower), tree(lower).as_deref()),
            (&path_ops::read_paths(upper), tree(upper).as_deref()),
        );
        let (w, h, space) = (self.doc.width, self.doc.height, self.doc.space());
        let mix = crate::path_ops::Mix::of(&self.doc);
        let (up, low) = (upper.id.clone(), lower.id.clone());
        self.tree_edit(None, |s| {
            for id in s.doc.layer_ids() {
                let Some(l) = s.doc.layer_mut(&id).filter(|l| l.extra.contains_key("texts")) else { continue };
                let mut specs = text_ops::read_texts(l);
                let mut changed = false;
                for src in specs.iter_mut().filter_map(|t| t.on_path.as_mut()?.source.as_mut()).filter(|src| src.layer == up) {
                    src.layer.clone_from(&low);
                    if let Some(new) = merged.id_map.get(&src.shape) {
                        src.shape.clone_from(new);
                    }
                    changed = true;
                }
                if changed {
                    text_ops::write_texts(l, &specs, w, h, space);
                }
            }
            if let Some(l) = s.doc.layer_mut(&low) {
                path_ops::write_paths_tree(l, &merged.paths, Some(&merged.tree), w, h, mix);
            }
            s.doc.remove(&up);
            s.active = low;
            Ok(())
        })
    }
}
