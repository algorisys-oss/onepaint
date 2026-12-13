//! Canvas size and image size (happypaint PE:5588-5702, 5826-5962).

use super::*;

/// Everything a canvas-level change replaces.
#[derive(Clone)]
pub(crate) struct DocShape {
    pub width: u32,
    pub height: u32,
    pub root: Vec<Node>,
    pub active: NodeId,
    pub saved: Vec<SavedSelection>,
    /// Guide lines move with the artwork, in the same undo step (happypaint
    /// v0.228.2).
    pub guide_lines: Vec<guides::GuideLine>,
    /// Artboards move and scale with the canvas too (`doc.artboards`).
    pub artboards: Option<serde_json::Value>,
}

fn map_layers(nodes: &mut [Node], f: &mut impl FnMut(&mut Layer)) {
    for n in nodes {
        match n {
            Node::Layer(l) => f(l),
            Node::Group(g) => map_layers(&mut g.children, f),
        }
    }
}

impl Session {
    fn shape(&self) -> DocShape {
        DocShape {
            width: self.doc.width,
            height: self.doc.height,
            root: self.doc.root.clone(),
            active: self.active.clone(),
            saved: self.saved.clone(),
            guide_lines: self.guides.lines.clone(),
            artboards: self.doc.extra.get("artboards").cloned(),
        }
    }

    pub(crate) fn apply_shape(&mut self, s: DocShape) {
        self.doc.width = s.width;
        self.doc.height = s.height;
        self.doc.root = s.root;
        self.active = s.active;
        self.saved = s.saved;
        self.guides.lines = s.guide_lines;
        match s.artboards {
            Some(v) => self.doc.extra.insert("artboards".into(), v),
            None => self.doc.extra.remove("artboards"),
        };
        self.set_selection_raw(None);
        self.events.push(Event::DocumentReplaced);
        self.events.push(Event::LayersChanged);
        self.mark_all_dirty();
    }

    fn record_shape(&mut self, before: DocShape) {
        let after = self.shape();
        self.record(Change::Document { before: Box::new(before), after: Box::new(after.clone()) }, 4096);
        self.apply_shape(after);
        self.doc.touch();
        self.history_changed();
    }

    /// Move or scale the artboards with the canvas.
    fn reframe_artboards(&mut self, f: impl FnOnce(&[onepaint_doc::artboards::Artboard]) -> Vec<onepaint_doc::artboards::Artboard>) {
        let boards = self.artboards();
        if !boards.is_empty() {
            self.doc.extra.insert("artboards".into(), serde_json::to_value(f(&boards)).unwrap_or_default());
        }
    }

    /// Move the guide lines with the artwork. Guides that end up off the
    /// canvas are kept (undo restores them anyway).
    fn reframe_guides(&mut self, sx: f64, sy: f64, dx: f64, dy: f64) {
        for g in &mut self.guides.lines {
            *g = g.reframed(sx, sy, dx, dy);
        }
    }

    /// Crop or extend at 1:1; content moves by (dx, dy). New mask area is white.
    pub(crate) fn resize_canvas(&mut self, width: u32, height: u32, dx: i32, dy: i32) -> Result<(), EngineError> {
        let (width, height) = (width.clamp(1, 16384), height.clamp(1, 16384));
        let before = self.shape();
        let old = Rect::new(dx, dy, self.doc.width as i32, self.doc.height as i32);
        let new = Rect::new(0, 0, width as i32, height as i32);
        map_layers(&mut self.doc.root, &mut |l| {
            // Vector masks move with the content, linked or not.
            if let Some(v) = l.vector_mask() {
                l.set_vector_mask(Some(v.transformed([1.0, 0.0, 0.0, 1.0, dx as f64, dy as f64])));
            }
            l.pixels = l.pixels.translated(dx, dy);
            l.height = l.height.as_ref().map(|h| h.translated(dx, dy));
            if let Some(m) = &l.mask {
                let mut m2 = m.translated(dx, dy);
                for y in 0..new.h {
                    for x in 0..new.w {
                        if !(x >= old.x && x < old.right() && y >= old.y && y < old.bottom()) {
                            m2.set(x, y, [1.0, 1.0, 1.0, 1.0]);
                        }
                    }
                }
                l.mask = Some(m2);
            }
        });
        self.shift_saved(width, height, dx, dy);
        self.reframe_guides(1.0, 1.0, dx as f64, dy as f64);
        self.reframe_artboards(|b| onepaint_doc::artboards::shift_artboards(b, f64::from(dx), f64::from(dy)));
        self.doc.width = width;
        self.doc.height = height;
        self.record_shape(before);
        Ok(())
    }

    /// Resample every layer and mask (bilinear, clamp-to-edge) to a new size.
    pub(crate) fn scale_image(&mut self, width: u32, height: u32) -> Result<(), EngineError> {
        let (width, height) = (width.clamp(1, 16384), height.clamp(1, 16384));
        let before = self.shape();
        let (sx, sy) = (width as f64 / self.doc.width as f64, height as f64 / self.doc.height as f64);
        let src_bounds = self.doc.bounds();
        let dst = Rect::new(0, 0, width as i32, height as i32);
        let resample = |s: &Surface| -> Surface {
            transform::resample(s.read_rect(src_bounds), src_bounds, transform::Affine::scale(sx, sy), dst, true)
        };
        map_layers(&mut self.doc.root, &mut |l| {
            if let Some(v) = l.vector_mask() {
                l.set_vector_mask(Some(v.transformed([sx, 0.0, 0.0, sy, 0.0, 0.0])));
            }
            l.pixels = resample(&l.pixels);
            // Relief keeps its height; only its footprint is resampled.
            l.height = l.height.as_ref().map(&resample);
            if let Some(m) = &l.mask {
                l.mask = Some(resample(m));
            }
        });
        self.resample_saved(width, height);
        self.reframe_guides(sx, sy, 0.0, 0.0);
        self.reframe_artboards(|b| onepaint_doc::artboards::scale_artboards(b, sx, sy));
        self.doc.width = width;
        self.doc.height = height;
        self.record_shape(before);
        Ok(())
    }
}
