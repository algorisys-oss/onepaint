//! Select Same (Illustrator's Select ▸ Same; happypaint
//! `engine/vector/select-same.ts`, v0.252.11): from the selected shapes,
//! every shape on the layer sharing an attribute with one of them.
//!
//! Colours compare at 8 bits a channel and leave opacity out (Illustrator's
//! rule); None matches None; a gradient matches the same gradient.

use onepaint_stroke::bezier::PathSpec;
use serde_json::Value;
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SameKind {
    Fill,
    Stroke,
    StrokeWeight,
    FillStroke,
    Appearance,
    Symbol,
}

impl SameKind {
    pub const ALL: [SameKind; 6] =
        [SameKind::Fill, SameKind::Stroke, SameKind::StrokeWeight, SameKind::FillStroke, SameKind::Appearance, SameKind::Symbol];

    /// The name everywhere but the Path ▾ chip.
    pub fn label(self) -> &'static str {
        match self {
            SameKind::Fill => "Fill colour",
            SameKind::Stroke => "Stroke colour",
            SameKind::StrokeWeight => "Stroke weight",
            SameKind::FillStroke => "Fill & stroke",
            SameKind::Appearance => "Appearance",
            SameKind::Symbol => "Symbol",
        }
    }

    /// The Path ▾ menu's chip.
    pub fn short(self) -> &'static str {
        match self {
            SameKind::Fill => "Fill",
            SameKind::Stroke => "Stroke",
            SameKind::StrokeWeight => "Weight",
            other => other.label(),
        }
    }
}

fn rgb(c: [f32; 3]) -> String {
    let b = |v: f32| (f64::from(v.clamp(0.0, 1.0)) * 255.0).round() as u8;
    format!("{},{},{}", b(c[0]), b(c[1]), b(c[2]))
}

fn fill_key(s: &PathSpec) -> String {
    match &s.fill {
        None => "none".into(),
        Some(f) => match &f.gradient {
            Some(g) => format!("g:{}", canon(&serde_json::to_value(g).unwrap_or_default())),
            None => format!("c:{}", rgb(f.color)),
        },
    }
}

fn stroke_key(s: &PathSpec) -> String {
    s.stroke.as_ref().map_or_else(|| "none".into(), |st| format!("c:{}", rgb(st.color)))
}

/// The weight, to a hundredth of a pixel.
fn weight_key(s: &PathSpec) -> String {
    s.stroke.as_ref().map_or_else(|| "none".into(), |st| format!("{}", (st.size * 100.0).round() / 100.0))
}

/// Everything that styles the shape, nothing that places it.
fn appearance_key(s: &PathSpec) -> String {
    let mut v = serde_json::to_value(s).unwrap_or_default();
    if let Some(o) = v.as_object_mut() {
        for k in ["subpaths", "id", "hidden", "locked", "symbol"] {
            o.remove(k);
        }
    }
    canon(&v)
}

/// JSON with every object's keys sorted, so key order never matters.
fn canon(v: &Value) -> String {
    match v {
        Value::Array(a) => format!("[{}]", a.iter().map(canon).collect::<Vec<_>>().join(",")),
        Value::Object(o) => {
            let mut keys: Vec<&String> = o.keys().filter(|k| !o[k.as_str()].is_null()).collect();
            keys.sort();
            let parts: Vec<String> = keys.iter().map(|k| format!("{}:{}", Value::String((*k).clone()), canon(&o[k.as_str()]))).collect();
            format!("{{{}}}", parts.join(","))
        }
        other => other.to_string(),
    }
}

/// The attribute `kind` compares, or `None` when the shape has nothing to
/// compare (`sameKey`).
pub fn same_key(s: &PathSpec, kind: SameKind) -> Option<String> {
    Some(match kind {
        SameKind::Fill => fill_key(s),
        SameKind::Stroke => stroke_key(s),
        SameKind::StrokeWeight => weight_key(s),
        SameKind::FillStroke => format!("{}|{}", fill_key(s), stroke_key(s)),
        SameKind::Appearance => appearance_key(s),
        SameKind::Symbol => return s.symbol.as_ref().map(|l| l.id.clone()),
    })
}

/// The indices of `paths` matching any of `picked` on `kind`, the picked
/// ones included; `skip` leaves out shapes that can't be selected (hidden,
/// locked).
pub fn select_same(paths: &[PathSpec], picked: &[usize], kind: SameKind, skip: impl Fn(usize) -> bool) -> Vec<usize> {
    let keys: HashSet<String> = picked.iter().filter_map(|&i| paths.get(i)).filter_map(|p| same_key(p, kind)).collect();
    if keys.is_empty() {
        return Vec::new();
    }
    (0..paths.len()).filter(|&i| !skip(i) && same_key(&paths[i], kind).is_some_and(|k| keys.contains(&k))).collect()
}
