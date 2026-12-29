//! Text and shapes (spec 66 V7): Create Outlines turns text into vector
//! shapes; type on a path follows its shape (happypaint
//! `text-outlines-action.ts` and `syncLinkedTexts`).

use super::*;
use crate::path_ops::{read_paths, write_paths, write_paths_tree};
use crate::text_ops::{read_texts, write_texts};
use onepaint_stroke::bezier::PathSpec;
use onepaint_text::TextSpec;
use onepaint_text::on_path::{first_usable, same_subpath, to_text_path};
use onepaint_vector::tree::{Group as ShapeGroup, VectorNode};

/// A text object's first line, trimmed to 24 characters (`'Text'` when
/// blank): the name of its outline group.
pub fn outline_name(s: &TextSpec) -> String {
    let line: String = s.text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").chars().take(24).collect();
    if line.trim().is_empty() { "Text".into() } else { line.trim().to_string() }
}

/// Re-derive the path of every text that follows a shape on `layer` (the
/// path is a copy; it only changes when the shape does).
pub(crate) fn sync_linked_texts(doc: &mut Document, layer: &str) {
    let Some(shapes) = doc.layer(layer).map(read_paths) else { return };
    let (w, h, space) = (doc.width, doc.height, doc.space());
    for id in doc.layer_ids() {
        let Some(l) = doc.layer_mut(&id) else { continue };
        if !l.extra.contains_key("texts") {
            continue;
        }
        let mut specs = read_texts(l);
        let mut changed = false;
        for s in &mut specs {
            let Some(tp) = s.on_path.as_mut() else { continue };
            let Some(src) = tp.source.as_ref().filter(|src| src.layer == layer) else { continue };
            let Some(shape) = shapes.iter().find(|p| p.id.as_deref() == Some(src.shape.as_str())) else { continue };
            let outline = onepaint_stroke::corners::geometry_of(shape);
            let Some(sub) = first_usable(&outline) else { continue };
            let next = to_text_path(sub, [s.x, s.y], s.rotation, s.font_size_px);
            if !same_subpath(&next, &tp.path) {
                tp.path = next;
                changed = true;
            }
        }
        if changed {
            write_texts(l, &specs, w, h, space);
        }
    }
}

impl Session {
    /// Text objects of `id` (all, or `indices`) as vector shapes on a new
    /// vector layer: the whole layer replaces the text layer (keeping its
    /// name, visibility, opacity and mode); some objects go to a layer
    /// above and leave the text layer. One group per object of more than
    /// one shape. Balloon text stays text. Returns the shapes made.
    pub(crate) fn create_outlines(&mut self, id: &str, indices: Option<Vec<usize>>) -> Result<usize, EngineError> {
        let texts = self.texts(id);
        if texts.is_empty() {
            return Err(EngineError::Invalid("not a text layer".into()));
        }
        let wanted: Vec<usize> = indices.unwrap_or_else(|| (0..texts.len()).collect()).into_iter().filter(|&i| i < texts.len()).collect();
        let targets: Vec<usize> = wanted.iter().copied().filter(|&i| texts[i].balloon.is_none()).collect();
        let mut specs: Vec<PathSpec> = Vec::new();
        let mut tree: Vec<VectorNode> = Vec::new();
        let mut grouped = false;
        for &i in &targets {
            let mut shapes = onepaint_text::outline::outline_specs(&texts[i]);
            for s in &mut shapes {
                s.id = Some(onepaint_doc::new_id());
            }
            let nodes: Vec<VectorNode> = shapes.iter().map(|s| VectorNode::Shape { id: s.id.clone().unwrap_or_default() }).collect();
            if nodes.len() > 1 {
                grouped = true;
                tree.push(VectorNode::Group {
                    group: ShapeGroup { id: onepaint_doc::new_id(), name: outline_name(&texts[i]), ..Default::default() },
                    children: nodes,
                });
            } else {
                tree.extend(nodes);
            }
            specs.extend(shapes);
        }
        if specs.is_empty() {
            return Err(EngineError::Invalid(if targets.is_empty() { "balloon".into() } else { "nothing to outline".into() }));
        }
        let count = specs.len();
        let whole = targets.len() == texts.len();
        let (w, h, space) = (self.doc.width, self.doc.height, self.doc.space());
        let mix = crate::path_ops::Mix::of(&self.doc);
        let source = self.doc.layer(id).cloned().ok_or_else(|| EngineError::NoSuchLayer(id.into()))?;
        let name = if whole { source.name.clone() } else { format!("{} outlines", outline_name(&texts[targets[0]])) };
        let mut l = Layer::new(&name);
        if whole {
            (l.visible, l.opacity, l.blend_mode) = (source.visible, source.opacity, source.blend_mode);
        }
        write_paths_tree(&mut l, &specs, grouped.then_some(tree.as_slice()), w, h, mix);
        let new_id = l.id.clone();
        let index = *self.doc.path_of(id).and_then(|p| p.last().copied()).as_ref().unwrap_or(&0);
        self.tree_edit(None, |s| {
            let parent = s.doc.parent_of(id).flatten();
            if whole {
                s.doc.remove(id);
                s.doc.insert(parent.as_deref(), index, Node::Layer(l));
            } else {
                if let Some(t) = s.doc.layer_mut(id) {
                    let left: Vec<TextSpec> =
                        texts.iter().enumerate().filter(|(i, _)| !targets.contains(i)).map(|(_, t)| t.clone()).collect();
                    write_texts(t, &left, w, h, space);
                }
                s.doc.insert(parent.as_deref(), index + 1, Node::Layer(l));
            }
            s.active = new_id;
            Ok(())
        })?;
        Ok(count)
    }

    /// Moving a text that follows a shape moves the shape (unless locked).
    pub(crate) fn carry_linked_shape(doc: &mut Document, before: &TextSpec, after: &TextSpec) {
        let (Some(b), Some(a)) = (before.on_path.as_ref(), after.on_path.as_ref()) else { return };
        let (Some(src), Some(_)) = (a.source.as_ref(), b.source.as_ref()) else { return };
        let (dx, dy) = (after.x - before.x, after.y - before.y);
        if dx == 0.0 && dy == 0.0 {
            return;
        }
        let (w, h) = (doc.width, doc.height);
        let mix = crate::path_ops::Mix::of(doc);
        let Some(l) = doc.layer_mut(&src.layer).filter(|l| !l.locked) else { return };
        let mut shapes = read_paths(l);
        let Some(shape) = shapes.iter_mut().find(|p| p.id.as_deref() == Some(src.shape.as_str())) else { return };
        if shape.locked {
            return;
        }
        *shape = onepaint_stroke::bezier::affine(shape, &onepaint_stroke::bezier::Affine { e: dx, f: dy, ..Default::default() });
        write_paths(l, &shapes, w, h, mix);
    }
}
