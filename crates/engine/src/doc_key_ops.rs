//! Document-level keys with undo: the symbol library (spec 66 V5), kept
//! in `doc.symbols` as happypaint writes it.

use super::*;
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
}
