//! Global swatches: the drawing's named colours (happypaint
//! `engine/vector/global-swatches.ts`, v0.245.0). A shape's fill or stroke
//! can link to one, and changing the swatch recolours every linked part.
//!
//! The drawing keeps the list (`doc.swatches`); a linked part carries the
//! swatch's id in `swatch` and still stores its own colour, so rendering
//! never reads the link. A link is trusted only while the part's colour
//! still equals the swatch's: an edit that changed the colour without
//! unlinking is never overwritten by a later swatch change.

use onepaint_stroke::bezier::{PathFill, PathSpec};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub type Rgb = [f32; 3];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GlobalSwatch {
    pub id: String,
    pub name: String,
    /// Straight RGB 0..1, as a path's colours.
    pub color: Rgb,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwatchPart {
    Fill,
    Stroke,
}

/// Colours within this per channel are the same colour.
const SAME: f32 = 1e-4;

pub fn same_color(a: Rgb, b: Rgb) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() <= SAME)
}

/// Stored data, cleaned: well-formed entries only, ids unique, names
/// trimmed (at most 60 characters), colours clamped.
pub fn sanitize_swatches(raw: Option<&serde_json::Value>) -> Vec<GlobalSwatch> {
    let Some(list) = raw.and_then(|v| v.as_array()) else { return Vec::new() };
    let mut out: Vec<GlobalSwatch> = Vec::new();
    for r in list {
        let Some(id) = r.get("id").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) else { continue };
        if out.iter().any(|s| s.id == id) {
            continue;
        }
        let Some(c) = r.get("color").and_then(|v| v.as_array()).filter(|c| c.len() >= 3) else { continue };
        let ch: Vec<Option<f32>> = c[..3].iter().map(|v| v.as_f64().filter(|x| x.is_finite()).map(|x| x.clamp(0.0, 1.0) as f32)).collect();
        let (Some(r0), Some(g0), Some(b0)) = (ch[0], ch[1], ch[2]) else { continue };
        let name = r.get("name").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty());
        let name = name.map_or_else(|| "Swatch".to_string(), |s| s.chars().take(60).collect());
        out.push(GlobalSwatch { id: id.to_string(), name, color: [r0, g0, b0] });
    }
    out
}

/// "Swatch N", the first N not taken.
pub fn next_swatch_name(lib: &[GlobalSwatch]) -> String {
    let mut n = lib.len() + 1;
    while lib.iter().any(|s| s.name == format!("Swatch {n}")) {
        n += 1;
    }
    format!("Swatch {n}")
}

fn part_of(spec: &PathSpec, part: SwatchPart) -> Option<(Rgb, Option<&str>, bool)> {
    match part {
        SwatchPart::Fill => spec.fill.as_ref().map(|f| (f.color, f.swatch.as_deref(), f.gradient.is_some())),
        SwatchPart::Stroke => spec.stroke.as_ref().map(|s| (s.color, s.swatch.as_deref(), false)),
    }
}

/// The swatch a part is linked to, only while its colour still matches.
pub fn linked_swatch<'a>(spec: &PathSpec, part: SwatchPart, lib: &'a [GlobalSwatch]) -> Option<&'a GlobalSwatch> {
    let (color, link, gradient) = part_of(spec, part)?;
    let link = link.filter(|_| !gradient)?;
    lib.iter().find(|s| s.id == link).filter(|s| same_color(color, s.color))
}

/// `spec` with `part` painted in the swatch and linked to it; `None` when
/// nothing would change. No fill gets one (at the stroke's opacity); no
/// stroke stays none; a gradient fill becomes solid.
pub fn apply_swatch(spec: &PathSpec, part: SwatchPart, sw: &GlobalSwatch) -> Option<PathSpec> {
    let mut out = spec.clone();
    match part {
        SwatchPart::Stroke => {
            let s = out.stroke.as_mut()?;
            if s.swatch.as_deref() == Some(sw.id.as_str()) && same_color(s.color, sw.color) {
                return None;
            }
            s.color = sw.color;
            s.swatch = Some(sw.id.clone());
        }
        SwatchPart::Fill => {
            if let Some(f) = &spec.fill
                && f.gradient.is_none()
                && f.swatch.as_deref() == Some(sw.id.as_str())
                && same_color(f.color, sw.color)
            {
                return None;
            }
            let opacity = spec.fill.as_ref().map(|f| f.opacity).or(spec.stroke.as_ref().map(|s| s.opacity)).unwrap_or(1.0);
            out.fill = Some(PathFill { color: sw.color, opacity, swatch: Some(sw.id.clone()), ..Default::default() });
        }
    }
    Some(out)
}

/// `spec` with `part`'s link removed (the colour stays); `None` when unlinked.
pub fn unlink_part(spec: &PathSpec, part: SwatchPart) -> Option<PathSpec> {
    let mut out = spec.clone();
    let link = match part {
        SwatchPart::Fill => &mut out.fill.as_mut()?.swatch,
        SwatchPart::Stroke => &mut out.stroke.as_mut()?.swatch,
    };
    link.take()?;
    Some(out)
}

/// Swatch `id` changed from `from` to `to` (`None`: it was deleted). Each
/// part linked to it whose colour is still `from` takes `to`, or loses its
/// link on delete; a linked part that drifted loses its link and keeps its
/// colour. `None` when no spec changed (no undo step for this layer).
pub fn recolor_linked(specs: &[PathSpec], id: &str, from: Rgb, to: Option<Rgb>) -> Option<Vec<PathSpec>> {
    let mut changed = false;
    let out = specs
        .iter()
        .map(|spec| {
            let mut s = spec.clone();
            for part in [SwatchPart::Fill, SwatchPart::Stroke] {
                let Some((color, link, gradient)) = part_of(&s, part) else { continue };
                if link != Some(id) {
                    continue;
                }
                let follows = !gradient && same_color(color, from);
                match to.filter(|_| follows) {
                    Some(t) if same_color(color, t) => continue,
                    Some(t) => match part {
                        SwatchPart::Fill => s.fill.as_mut().map(|f| f.color = t),
                        SwatchPart::Stroke => s.stroke.as_mut().map(|st| st.color = t),
                    }
                    .unwrap_or_default(),
                    None => s = unlink_part(&s, part).unwrap_or(s),
                }
                changed = true;
            }
            s
        })
        .collect();
    changed.then_some(out)
}

/// How many shape parts (fills + strokes) follow each swatch.
pub fn swatch_usage<'a>(layers: impl IntoIterator<Item = &'a [PathSpec]>, lib: &[GlobalSwatch]) -> HashMap<String, usize> {
    let mut n = HashMap::new();
    for spec in layers.into_iter().flatten() {
        for part in [SwatchPart::Fill, SwatchPart::Stroke] {
            if let Some(sw) = linked_swatch(spec, part, lib) {
                *n.entry(sw.id.clone()).or_insert(0) += 1;
            }
        }
    }
    n
}
