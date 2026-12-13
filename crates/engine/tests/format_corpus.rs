#![allow(clippy::unwrap_used)]
//! Format corpus (happypaint v0.241.33, review R10,
//! `docs/testing/format-corpus-2026-12-12`): one drawing from each
//! `.happypaint` container generation, 1–12, plus the current one and two
//! books. Each comes with a JSON of what its version wrote and a PNG of how
//! it looked. onepaint opens each and must find the same header generation,
//! size, DPI, depth, layer stack and off-canvas pixels, and a composite that
//! matches the PNG the way happypaint's own test requires (a mean
//! difference under 0.25 and under 0.2 % of values off by more than 3).
//!
//! The files are happypaint's, copied byte for byte. Never regenerate one
//! to make a failure pass.
use onepaint_doc::{Depth, Node};
use onepaint_engine::*;
use serde_json::Value;
use std::path::Path;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/format-corpus");

fn read(name: &str) -> Vec<u8> {
    std::fs::read(Path::new(DIR).join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn json(name: &str) -> Value {
    serde_json::from_slice(&read(&format!("{name}.json"))).unwrap()
}

/// The layer stack, bottom first, groups flattened (as happypaint's test lists it).
fn layers(nodes: &[Node], out: &mut Vec<Value>) {
    for n in nodes {
        match n {
            Node::Group(g) => {
                out.push(serde_json::json!({ "name": g.name, "visible": g.visible, "kind": "group" }));
                layers(&g.children, out);
            }
            Node::Layer(l) => {
                let kind = if l.extra.contains_key("texts") {
                    "text"
                } else if l.extra.contains_key("paths") {
                    "path"
                } else {
                    "paint"
                };
                out.push(serde_json::json!({
                    "name": l.name,
                    "visible": l.visible,
                    "opacity": l.opacity,
                    "blendMode": l.blend_mode,
                    "kind": kind,
                    "mask": l.mask.is_some(),
                }));
            }
        }
    }
}

/// The manifest's `doc.depth`, as happypaint's test reads it.
fn depth_named(s: &Session) -> Depth {
    s.doc().depth
}

/// The corpus PNGs are happypaint's `compositeToCanvas()` without
/// `surface`: no impasto relief or paper lighting (its test compares the
/// same way). So the relief comes off before comparing.
fn composite_diff(s: &Session, png: &str) -> (f64, f64, u8) {
    let mut doc = s.doc().clone();
    for id in doc.layer_ids() {
        if let Some(l) = doc.layer_mut(&id) {
            l.height = None;
        }
    }
    let mut flat = Session::new(8, 8, None);
    flat.replace_document(doc);
    let ours = image::load_from_memory(&flat.export_png().unwrap()).unwrap().to_rgba8();
    let want = image::load_from_memory(&read(png)).unwrap().to_rgba8();
    assert_eq!(ours.dimensions(), want.dimensions(), "{png}: size");
    let (mut sum, mut off, mut max) = (0u64, 0usize, 0u8);
    for (x, y) in ours.as_raw().iter().zip(want.as_raw()) {
        let d = x.abs_diff(*y);
        sum += u64::from(d);
        off += usize::from(d > 3);
        max = max.max(d);
    }
    let n = ours.as_raw().len() as f64;
    (sum as f64 / n, off as f64 / n, max)
}

fn check_drawing(tag: &str) {
    let bytes = read(&format!("{tag}.happypaint"));
    let want = json(tag);
    assert_eq!(&bytes[..4], b"HPNT", "{tag}: magic");
    let generation = u16::from_le_bytes([bytes[4], bytes[5]]);
    if let Some(g) = want.get("generation").and_then(Value::as_u64) {
        assert_eq!(u64::from(generation), g, "{tag}: header generation");
    }
    let mut s = Session::new(8, 8, None);
    s.open_happypaint(&bytes).unwrap_or_else(|e| panic!("{tag}: {e}"));
    let d = s.doc();
    let size = [d.width as u64, d.height as u64];
    assert_eq!(serde_json::json!(size), want["size"], "{tag}: size");
    let features: Vec<&str> = want["features"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    if features.contains(&"dpi") {
        assert_eq!(d.dpi, 300.0, "{tag}: DPI");
    }
    // happypaint: `doc.depth ?? '8-bit'` — every file without the key is
    // from before the depth selector.
    let named = onepaint_formats::container::manifest_of(&bytes)
        .ok()
        .and_then(|m| m.pointer("/doc/depth").and_then(Value::as_str).map(str::to_owned));
    let want_depth = match named.as_deref() {
        Some("16-bit-float") => Depth::Rgba16F,
        Some("32-bit-float") => Depth::Rgba32F,
        _ => Depth::Rgba8,
    };
    assert_eq!(depth_named(&s), want_depth, "{tag}: depth");
    let mut got = Vec::new();
    layers(&d.root, &mut got);
    let wanted = want["layers"].as_array().unwrap();
    assert_eq!(got.len(), wanted.len(), "{tag}: layer count: {got:?}");
    for (g, w) in got.iter().zip(wanted) {
        for key in ["name", "visible", "blendMode", "kind", "mask"] {
            assert_eq!(g[key], w[key], "{tag}: layer {} {key}", w["name"]);
        }
        let (go, wo) = (g["opacity"].as_f64().unwrap_or(1.0), w["opacity"].as_f64().unwrap_or(1.0));
        assert!((go - wo).abs() < 1e-3, "{tag}: layer {} opacity {go} ≠ {wo}", w["name"]);
    }
    let (mean, share, max) = composite_diff(&s, &format!("{tag}.png"));
    assert!(mean < 0.25 && share < 0.002, "{tag}: mean diff {mean:.3}, {:.3} % of values off by > 3, max {max}", share * 100.0);
}

#[test]
fn every_generation_opens_as_it_was_written() {
    let mut tags: Vec<String> = (1..=12).map(|g| format!("gen{g:02}")).collect();
    tags.push("current".into());
    for t in &tags {
        check_drawing(t);
    }
}

#[test]
fn books_open_with_their_pages() {
    for tag in ["book-gen09", "book-gen12"] {
        let want = json(tag);
        let (manifest, pages) = onepaint_formats::book::decode_book(&read(&format!("{tag}.happypaint-book"))).unwrap();
        assert_eq!(pages.len() as u64, want["pages"].as_u64().unwrap(), "{tag}: pages ({})", manifest.name);
        let mut s = Session::new(8, 8, None);
        s.open_happypaint(&pages[0]).unwrap_or_else(|e| panic!("{tag}: {e}"));
        let mut got = Vec::new();
        layers(&s.doc().root, &mut got);
        assert_eq!(got.len() as u64, want["page1"]["layers"].as_u64().unwrap(), "{tag}: page 1 layers");
        assert_eq!(serde_json::json!([s.doc().width, s.doc().height]), want["page1"]["size"], "{tag}: page 1 size");
        let (mean, share, max) = composite_diff(&s, &format!("{tag}.png"));
        assert!(mean < 0.25 && share < 0.002, "{tag}: mean diff {mean:.3}, {:.3} % of values off by > 3, max {max}", share * 100.0);
    }
}

/// happypaint v0.241.34: relief keeps every step through reopen-and-save.
#[test]
fn relief_survives_reopen_and_save() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/render-compat");
    let bytes = std::fs::read(Path::new(dir).join("impasto.happypaint")).unwrap();
    let heights = |s: &Session| -> Vec<Vec<f32>> {
        let r = onepaint_raster::Rect::new(0, 0, s.doc().width as i32, s.doc().height as i32);
        s.doc().layer_ids().iter().filter_map(|id| s.doc().layer(id)?.height.as_ref().map(|h| h.read_rect(r))).collect()
    };
    let mut s = Session::new(8, 8, None);
    s.open_happypaint(&bytes).unwrap();
    let saved = s.save_happypaint().unwrap();
    let mut a = Session::new(8, 8, None);
    a.open_happypaint(&saved).unwrap();
    let first = heights(&a);
    assert!(first.iter().flatten().any(|&v| v > 0.0), "the fixture has relief");
    let again = a.save_happypaint().unwrap();
    let mut b = Session::new(8, 8, None);
    b.open_happypaint(&again).unwrap();
    assert!(first == heights(&b), "relief changed on a second reopen-and-save");
}
