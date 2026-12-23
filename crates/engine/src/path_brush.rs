//! A brush path keeps the brush it was drawn with (happypaint v0.241.26,
//! `engine/stroke/path-brush.ts`): its stroke holds a copy of the brush's
//! settings, so editing or deleting the brush later, or opening the drawing
//! where the brush isn't installed, can't change how the path looks. The
//! drawing carries the custom tips and grains those copies use
//! (`doc.assets`), and opening it registers them for the run.

use onepaint_brush::{BrushPreset, USER_GRAIN_PREFIX, USER_TIP_PREFIX};
use onepaint_doc::{Document, Node};
use onepaint_stroke::bezier::{PathSpec, PathStroke};
use serde_json::Value;

/// A brush's settings as a path keeps them: everything but `id`, `category`
/// and `tip` (happypaint `snapshotBrush`). `brushId` stays on the stroke as
/// a label.
pub fn snapshot(b: &BrushPreset) -> Value {
    let mut v = serde_json::to_value(b).unwrap_or_default();
    if let Some(o) = v.as_object_mut() {
        for k in ["id", "category", "tip"] {
            o.remove(k);
        }
    }
    v
}

/// The brush a stroke draws with: its own copy, else the brush its id
/// names now, else the first preset. A copy is laid over the named (or
/// first) preset, so fields a later version added keep their defaults.
pub fn brush_for(st: &PathStroke) -> BrushPreset {
    let base = onepaint_brush::preset(&st.brush_id).unwrap_or_else(|| onepaint_brush::presets().remove(0));
    let Some(Value::Object(copy)) = &st.brush else { return base };
    let Ok(Value::Object(mut merged)) = serde_json::to_value(&base) else { return base };
    for (k, v) in copy {
        if !matches!(k.as_str(), "id" | "category") {
            merged.insert(k.clone(), v.clone());
        }
    }
    serde_json::from_value(Value::Object(merged)).unwrap_or(base)
}

/// Visit every path stroke in the document's path layers.
fn for_each_stroke(nodes: &mut [Node], f: &mut impl FnMut(&mut PathStroke)) {
    for n in nodes {
        match n {
            Node::Group(g) => for_each_stroke(&mut g.children, f),
            Node::Layer(l) => {
                let Some(v) = l.extra.get("paths") else { continue };
                let Ok(mut specs) = serde_json::from_value::<Vec<PathSpec>>(v.clone()) else { continue };
                let before = specs.clone();
                for st in specs.iter_mut().filter_map(|s| s.stroke.as_mut()) {
                    f(st);
                }
                if specs != before {
                    l.extra.insert("paths".into(), serde_json::to_value(&specs).unwrap_or_default());
                }
            }
        }
    }
}

/// Give every stroke without a copy the brush its id names now
/// (happypaint `freezeStroke`, on open): from here on it keeps that look.
/// An id that names nothing is left as it is.
pub fn freeze(doc: &mut Document) {
    for_each_stroke(&mut doc.root, &mut |st| {
        if st.brush.is_none()
            && let Some(b) = onepaint_brush::preset_as_before(&st.brush_id)
        {
            st.brush = Some(snapshot(&b));
        }
    });
}

/// Register the tips and grains a drawing carries, for this run; ids already
/// known are left alone (happypaint `registerBrushAssets`).
pub fn register_assets(doc: &Document) {
    for a in onepaint_formats::assets_of(doc) {
        if matches!(a.kind.as_str(), "tip" | "grain") {
            onepaint_brush::register_drawing_asset(a.kind == "grain", &a.id, a.name.as_deref(), &a.bytes);
        }
    }
}

/// The custom tips and grains the document uses: those its path brushes
/// name, and its paper's grain. Tips first, then grains, each sorted by id
/// (happypaint `brushAssetsForSave`).
pub fn assets_for_save(doc: &Document) -> Vec<onepaint_formats::Asset> {
    let mut tips = std::collections::BTreeSet::new();
    let mut grains = std::collections::BTreeSet::new();
    let mut root = doc.root.clone();
    for_each_stroke(&mut root, &mut |st| {
        if st.brush.is_some() {
            let b = brush_for(st);
            if b.tip_id.starts_with(USER_TIP_PREFIX) {
                tips.insert(b.tip_id.clone());
            }
            if let Some(g) = b.grain.as_ref().filter(|g| g.id.starts_with(USER_GRAIN_PREFIX)) {
                grains.insert(g.id.clone());
            }
        }
    });
    if let Some(g) =
        doc.extra.get("paper").and_then(|p| p.get("grainId")).and_then(Value::as_str).filter(|g| g.starts_with(USER_GRAIN_PREFIX))
    {
        grains.insert(g.to_string());
    }
    let asset = |kind: &str, id: &String| {
        let (mask, name) = onepaint_brush::user_asset(id)?;
        Some(onepaint_formats::Asset { kind: kind.into(), id: id.clone(), name, sha256: None, bytes: mask.to_u8().into() })
    };
    tips.iter().filter_map(|id| asset("tip", id)).chain(grains.iter().filter_map(|id| asset("grain", id))).collect()
}
