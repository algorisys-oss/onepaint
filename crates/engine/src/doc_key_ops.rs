//! Document-level keys with undo: the symbol library and the artboards
//! (spec 66 V5), kept in `doc.symbols` and `doc.artboards` as happypaint
//! writes them.

use super::*;
use onepaint_stroke::art_brush::{StrokeArt, sanitize_art_list};
use onepaint_vector::symbols::{SymbolDef, sanitize_library};

impl Session {
    /// Write or remove one `doc` key without history (undo, redo).
    pub(crate) fn put_doc_key(&mut self, key: &str, value: Option<serde_json::Value>) {
        match value {
            Some(v) => self.doc.extra.insert(key.into(), v),
            None => self.doc.extra.remove(key),
        };
        self.events.push(Event::DocKeyChanged(key.into()));
    }

    /// Change one `doc` key as an undo step; no step when it is unchanged.
    pub(crate) fn set_doc_key(&mut self, key: &str, value: Option<serde_json::Value>) {
        let before = self.doc.extra.get(key).cloned();
        if before == value {
            return;
        }
        let bytes = 64 + value.as_ref().map_or(0, |v| v.to_string().len());
        self.put_doc_key(key, value.clone());
        self.record(Change::DocKey { key: key.into(), before, after: value }, bytes);
        self.history_changed();
    }

    /// The symbol library as stored (junk dropped). Use
    /// `vector::symbols::symbol_entries` to add the symbols copies use.
    pub fn symbol_library(&self) -> Vec<SymbolDef> {
        sanitize_library(self.doc.extra.get("symbols"))
    }

    pub(crate) fn set_symbol_library(&mut self, symbols: Vec<SymbolDef>) {
        let value = (!symbols.is_empty()).then(|| serde_json::to_value(&symbols).unwrap_or_default());
        self.set_doc_key("symbols", value);
    }

    /// The drawing's global swatches (happypaint v0.245.0), junk dropped.
    /// Kept in `doc.swatches`; they never affect rendering.
    pub fn global_swatches(&self) -> Vec<onepaint_vector::swatches::GlobalSwatch> {
        onepaint_vector::swatches::sanitize_swatches(self.doc.extra.get("swatches"))
    }

    pub(crate) fn set_global_swatches(&mut self, swatches: Vec<onepaint_vector::swatches::GlobalSwatch>) {
        let clean = onepaint_vector::swatches::sanitize_swatches(serde_json::to_value(&swatches).ok().as_ref());
        let value = (!clean.is_empty()).then(|| serde_json::to_value(&clean).unwrap_or_default());
        self.set_doc_key("swatches", value);
    }

    /// The drawing's own art, scatter and pattern brushes (happypaint
    /// v0.265.0), junk dropped. Kept in `doc.artBrushes`, for picking only: a
    /// stroke has its own copy.
    pub fn art_brushes(&self) -> Vec<StrokeArt> {
        sanitize_art_list(self.doc.extra.get("artBrushes"))
    }

    /// A built-in brush or one of the drawing's, by id.
    pub fn art_brush(&self, id: &str) -> Option<StrokeArt> {
        onepaint_stroke::art_presets::art_preset(id).or_else(|| self.art_brushes().into_iter().find(|b| b.id == id))
    }

    pub(crate) fn set_art_brushes(&mut self, brushes: &[StrokeArt]) {
        let clean = sanitize_art_list(serde_json::to_value(brushes).ok().as_ref());
        let value = (!clean.is_empty()).then(|| serde_json::to_value(&clean).unwrap_or_default());
        self.set_doc_key("artBrushes", value);
    }

    /// Every vector layer's shapes, in layer order, with the layer ids.
    pub fn vector_layers(&self) -> Vec<(NodeId, Vec<onepaint_stroke::bezier::PathSpec>)> {
        self.doc
            .layer_ids()
            .into_iter()
            .filter(|id| self.doc.layer(id).is_some_and(|l| l.extra.contains_key("paths")))
            .map(|id| {
                let p = self.paths(&id);
                (id, p)
            })
            .collect()
    }

    /// The artboards, in export order (junk dropped, ids repaired).
    pub fn artboards(&self) -> Vec<onepaint_doc::artboards::Artboard> {
        onepaint_doc::artboards::sanitize_artboards(self.doc.extra.get("artboards"), &mut || format!("ab-{}", onepaint_doc::new_id()))
    }

    pub(crate) fn set_artboards(&mut self, boards: Vec<onepaint_doc::artboards::Artboard>) {
        let value = (!boards.is_empty()).then(|| serde_json::to_value(&boards).unwrap_or_default());
        self.set_doc_key("artboards", value);
    }

    /// Every artboard cut from what you see and encoded: (board, bytes).
    /// Parts of a board off the canvas are transparent (white in a JPEG).
    /// Every artboard cut from what you see: (board, linear premultiplied
    /// pixels, width, height). Off-canvas parts are transparent.
    pub(crate) fn artboard_crops(&self) -> Vec<(onepaint_doc::artboards::Artboard, Vec<f32>, u32, u32)> {
        let boards = self.artboards();
        if boards.is_empty() {
            return Vec::new();
        }
        let flat = self.flatten_linear();
        let (cw, ch) = (self.doc.width as i64, self.doc.height as i64);
        let mut out = Vec::with_capacity(boards.len());
        for b in boards {
            let (bx, by, bw, bh) = (b.x as i64, b.y as i64, (b.width as i64).max(1), (b.height as i64).max(1));
            let mut px = vec![0.0f32; (bw * bh * 4) as usize];
            for y in 0..bh {
                let sy = by + y;
                if !(0..ch).contains(&sy) {
                    continue;
                }
                let x0 = bx.max(0);
                let x1 = (bx + bw).min(cw);
                if x0 >= x1 {
                    continue;
                }
                let src = ((sy * cw + x0) * 4) as usize..((sy * cw + x1) * 4) as usize;
                let dst = ((y * bw + (x0 - bx)) * 4) as usize;
                px[dst..dst + src.len()].copy_from_slice(&flat[src]);
            }
            out.push((b, px, bw as u32, bh as u32));
        }
        out
    }

    /// Every artboard cut from what you see and encoded: (board, bytes).
    /// Parts of a board off the canvas are transparent (white in a JPEG).
    /// `o.scale` is a whole 1..=3 (@2x, @3x: resampled smoothly; the DPI
    /// goes up with it, so the print size stays).
    pub fn export_artboards(
        &self,
        o: &onepaint_formats::export::ExportOptions,
    ) -> Result<Vec<(onepaint_doc::artboards::Artboard, Vec<u8>)>, EngineError> {
        let k = o.scale.round().clamp(1.0, 3.0);
        let o = onepaint_formats::export::ExportOptions {
            scale: k,
            dpi: self.doc.dpi * k,
            display_p3: self.doc.color_space == "display-p3",
            ..*o
        };
        let press = onepaint_color::cmyk::builtin_press();
        let mut out = Vec::new();
        for (b, px, w, h) in self.artboard_crops() {
            let bytes = onepaint_formats::export::export_flat_with(&px, w, h, &o, press)?.0;
            out.push((b, bytes));
        }
        Ok(out)
    }
}
