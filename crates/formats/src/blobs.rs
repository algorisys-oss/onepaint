//! Chunks onepaint keeps without interpreting them: a layer's Photoshop
//! record (`psd`), the document's PSD shell (`doc.psd`) and its brush tips,
//! grains and fonts (`doc.assets`, happypaint v0.241.24–27). A chunk ref
//! is an offset into one file, so it can't be kept as plain JSON: the reader
//! swaps each ref for a `{"$blob": key}` marker and keeps the bytes in the
//! document's [`HappySource`]; the writer stores them again and puts a fresh
//! ref back. A marker whose bytes are gone is dropped with its entry.

use crate::{FormatError, Writer, chunk, fnv_pair};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::Arc;

const MARKER: &str = "$blob";

/// What a `.happypaint` reader keeps beside the document (in
/// [`onepaint_doc::Document::source`]).
#[derive(Clone, Debug, Default)]
pub struct HappySource {
    /// The manifest's `app`: who saved the file.
    pub written_by: Option<String>,
    /// Kept chunks by marker key.
    pub blobs: HashMap<String, Arc<[u8]>>,
}

impl HappySource {
    /// The document's, when it was read from a `.happypaint`.
    pub fn of(doc: &onepaint_doc::Document) -> Option<&HappySource> {
        doc.source.as_ref()?.downcast_ref()
    }

    /// The bytes behind a marker (or behind a value holding one in `chunk`).
    pub fn bytes(&self, v: &Value) -> Option<&Arc<[u8]>> {
        let m = v.get(MARKER).or_else(|| v.get("chunk")?.get(MARKER))?;
        self.blobs.get(m.as_str()?)
    }
}

/// Read side: swap the chunk ref at `o[key]` for a marker, keeping its bytes.
/// `false` when the ref is damaged or past the end of the file (the caller
/// drops the entry).
fn lift(o: &mut Map<String, Value>, key: &str, chunks: &[u8], src: &mut HappySource) -> Result<bool, FormatError> {
    let Some(r) = o.get(key) else { return Ok(false) };
    let bytes = chunk(chunks, r)?;
    if bytes.is_empty() {
        return Ok(false);
    }
    let k = format!("{}-{}", fnv_pair(bytes), bytes.len());
    src.blobs.entry(k.clone()).or_insert_with(|| bytes.into());
    o.insert(key.into(), json!({ MARKER: k }));
    Ok(true)
}

/// A node's `psd` record: kept, or dropped when damaged.
pub(crate) fn lift_node(o: &mut Map<String, Value>, chunks: &[u8], src: &mut HappySource) -> Result<(), FormatError> {
    if let Some(Value::Object(p)) = o.get_mut("psd") {
        if !lift(p, "chunk", chunks, src)? {
            o.remove("psd");
        }
    } else {
        o.remove("psd");
    }
    Ok(())
}

/// `doc.psd` and `doc.assets`. Assets are filtered as happypaint reads them:
/// a known kind, a 1–200 character id, a sound chunk; `name` cut to 200 and
/// `sha256` kept only as 64 lowercase hex digits.
pub(crate) fn lift_doc(d: &mut Map<String, Value>, chunks: &[u8], src: &mut HappySource) -> Result<(), FormatError> {
    lift_node(d, chunks, src)?;
    let Some(list) = d.remove("assets") else { return Ok(()) };
    let mut out = Vec::new();
    for a in list.as_array().into_iter().flatten() {
        let Some(mut a) = a.as_object().cloned() else { continue };
        let kind_ok = matches!(a.get("kind").and_then(Value::as_str), Some("tip" | "grain" | "font"));
        let id_ok = a.get("id").and_then(Value::as_str).is_some_and(|i| (1..=200).contains(&i.chars().count()));
        if !kind_ok || !id_ok || !lift(&mut a, "chunk", chunks, src)? {
            continue;
        }
        if let Some(n) = a.get("name") {
            match n.as_str() {
                Some(n) => {
                    let n: String = n.chars().take(200).collect();
                    a.insert("name".into(), json!(n));
                }
                None => {
                    a.remove("name");
                }
            }
        }
        if a.get("sha256")
            .and_then(Value::as_str)
            .is_some_and(|h| !(h.len() == 64 && h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))))
        {
            a.remove("sha256");
        }
        out.push(Value::Object(a));
    }
    if !out.is_empty() {
        d.insert("assets".into(), Value::Array(out));
    }
    Ok(())
}

/// Write side: store the bytes behind a marker at `o[key]` and put the ref
/// there. `false` when the bytes are gone.
fn lower(o: &mut Map<String, Value>, key: &str, w: &mut Writer, src: Option<&HappySource>) -> bool {
    let Some(bytes) = o.get(key).and_then(|v| src?.bytes(v)).cloned() else { return false };
    let r = w.push(&bytes);
    o.insert(key.into(), r);
    true
}

/// A node's or the doc's `psd`, made writable. Returns whether it is stored
/// compactly (the file then requires `psd-compact`).
pub(crate) fn lower_psd(o: &mut Map<String, Value>, w: &mut Writer, src: Option<&HappySource>) -> bool {
    let Some(Value::Object(mut p)) = o.remove("psd") else { return false };
    if !lower(&mut p, "chunk", w, src) {
        return false;
    }
    let compact = p.get("compact").and_then(Value::as_bool) == Some(true);
    o.insert("psd".into(), Value::Object(p));
    compact
}

/// `doc.assets`, made writable; entries whose bytes are gone are dropped.
pub(crate) fn lower_assets(d: &mut Map<String, Value>, w: &mut Writer, src: Option<&HappySource>) {
    let Some(list) = d.remove("assets") else { return };
    let out: Vec<Value> = list
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| {
            let mut a = a.as_object()?.clone();
            lower(&mut a, "chunk", w, src).then_some(Value::Object(a))
        })
        .collect();
    if !out.is_empty() {
        d.insert("assets".into(), Value::Array(out));
    }
}

/// Append `extra` assets to `doc.assets`, skipping any whose kind and id are
/// already listed.
pub(crate) fn add_assets(d: &mut Map<String, Value>, w: &mut Writer, extra: &[crate::Asset]) {
    if extra.is_empty() {
        return;
    }
    let mut list = d.remove("assets").and_then(|v| v.as_array().cloned()).unwrap_or_default();
    for a in extra {
        let have = list
            .iter()
            .any(|e| e.get("kind").and_then(Value::as_str) == Some(&a.kind) && e.get("id").and_then(Value::as_str) == Some(&a.id));
        if have || a.bytes.is_empty() {
            continue;
        }
        let mut e = Map::new();
        e.insert("kind".into(), json!(a.kind));
        e.insert("id".into(), json!(a.id));
        if let Some(n) = &a.name {
            e.insert("name".into(), json!(n));
        }
        if let Some(h) = &a.sha256 {
            e.insert("sha256".into(), json!(h));
        }
        e.insert("chunk".into(), w.push(&a.bytes));
        list.push(Value::Object(e));
    }
    if !list.is_empty() {
        d.insert("assets".into(), Value::Array(list));
    }
}

/// The document's assets with their bytes, as read (`kind`, `id`, `name`,
/// `sha256`, bytes); entries whose bytes are gone are left out.
pub fn assets_of(doc: &onepaint_doc::Document) -> Vec<crate::Asset> {
    let Some(src) = HappySource::of(doc) else { return Vec::new() };
    let s = |a: &Value, k: &str| a.get(k).and_then(Value::as_str).map(str::to_string);
    doc.extra
        .get("assets")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|a| {
            Some(crate::Asset {
                kind: s(a, "kind")?,
                id: s(a, "id")?,
                name: s(a, "name"),
                sha256: s(a, "sha256"),
                bytes: src.bytes(a)?.clone(),
            })
        })
        .collect()
}
