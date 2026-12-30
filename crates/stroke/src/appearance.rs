//! Several fills and strokes on one shape (happypaint
//! `engine/vector/appearance.ts`, v0.250.0; Illustrator's Appearance panel).
//!
//! `PathSpec::appearance` lists extra paints bottom → top: a fill, a plain
//! stroke, or `Base`, which marks where the shape's own fill then stroke are
//! drawn. Without a `Base` entry the shape's own paint goes on top. Absent
//! (or empty) means the shape draws exactly as before.
//!
//! [`paints_of`] expands a shape into single-paint parts in drawing order.
//! Every reader that draws, exports, measures or hit-tests a shape goes
//! through it. A shape without a stack is borrowed as it is.

use std::borrow::Cow;

use crate::arrowheads::{HeadRole, has_heads, headed_parts};
use crate::art_brush::{art_of, art_parts};
use crate::bezier::{AppearanceEntry, PathFill, PathSpec, PathStroke, StrokeKind};

/// Does the shape carry an appearance stack?
pub fn has_appearance(spec: &PathSpec) -> bool {
    spec.appearance.as_ref().is_some_and(|l| !l.is_empty())
}

/// Does any stroke of the shape (its own or the stack's) draw arrowheads?
pub fn any_heads(spec: &PathSpec) -> bool {
    all_strokes(spec).into_iter().any(|s| has_heads(Some(s)))
}

/// Does any stroke of the shape draw a brush's artwork (v0.265.0)?
pub fn any_art(spec: &PathSpec) -> bool {
    all_strokes(spec).into_iter().any(|s| art_of(Some(s)).is_some())
}

/// Does the shape draw as several parts (a stack, arrowheads or a brush)?
pub fn splits(spec: &PathSpec) -> bool {
    has_appearance(spec) || any_heads(spec) || any_art(spec)
}

/// The shape with lines where its strokes draw artwork: for hit-testing,
/// which goes by the line, and is cheaper.
pub fn without_art(spec: &PathSpec) -> Cow<'_, PathSpec> {
    if any_art(spec) {
        Cow::Owned(map_paints(spec, PathFill::clone, |s| PathStroke { art: None, ..s.clone() }))
    } else {
        Cow::Borrowed(spec)
    }
}

/// The shape as single-paint parts, bottom first. Hidden entries are left
/// out. The parts share the shape's geometry, id and fill rule; a stroke part
/// has no fill and a fill part no stroke.
pub fn paints_of(spec: &PathSpec) -> Cow<'_, [PathSpec]> {
    if !splits(spec) {
        return Cow::Borrowed(std::slice::from_ref(spec));
    }
    Cow::Owned(parts(spec).into_iter().map(|(p, _)| p).collect())
}

/// The parts, each marked when it is the shape's own whole paint. Arrowheads
/// split a stroke part into its line and its heads; a brush draws its
/// artwork, with no arrowheads.
fn parts(spec: &PathSpec) -> Vec<(PathSpec, bool)> {
    let out = if has_appearance(spec) { stack_parts(spec) } else { vec![(spec.clone(), true)] };
    if !any_heads(spec) && !any_art(spec) {
        return out;
    }
    out.into_iter()
        .flat_map(|(p, own)| {
            let art = art_of(p.stroke.as_ref()).is_some();
            let own = own && !art && !has_heads(p.stroke.as_ref());
            let parts = if art { art_parts(p) } else { headed_parts(p) };
            parts.into_iter().map(move |p| (p, own))
        })
        .collect()
}

fn stack_parts(spec: &PathSpec) -> Vec<(PathSpec, bool)> {
    let list = spec.appearance.as_deref().unwrap_or_default();
    // The drop shadow belongs to the whole shape, not to each part (v0.251.0).
    let base = PathSpec { appearance: None, ..crate::effects::without_shadow(spec) };
    let bare = PathSpec { fill: None, stroke: None, ..base.clone() };
    let mut out = Vec::with_capacity(list.len() + 1);
    let mut placed = false;
    for e in list {
        match e {
            AppearanceEntry::Base => {
                if !placed {
                    out.push((base.clone(), true));
                }
                placed = true;
            }
            AppearanceEntry::Fill { hidden: true, .. } | AppearanceEntry::Stroke { hidden: true, .. } => {}
            AppearanceEntry::Fill { fill, .. } => out.push((PathSpec { fill: Some(fill.clone()), ..bare.clone() }, false)),
            AppearanceEntry::Stroke { stroke, .. } => out.push((PathSpec { stroke: Some(stroke.clone()), ..bare.clone() }, false)),
        }
    }
    if !placed {
        out.push((base, true));
    }
    out
}

/// Every stroke style the shape draws (its own and the stack's, hidden too).
pub fn all_strokes(spec: &PathSpec) -> Vec<&PathStroke> {
    let stack = spec.appearance.iter().flatten().filter_map(|e| match e {
        AppearanceEntry::Stroke { stroke, .. } => Some(stroke),
        _ => None,
    });
    spec.stroke.iter().chain(stack).collect()
}

/// Every fill style the shape draws (its own and the stack's).
pub fn all_fills(spec: &PathSpec) -> Vec<&PathFill> {
    let stack = spec.appearance.iter().flatten().filter_map(|e| match e {
        AppearanceEntry::Fill { fill, .. } => Some(fill),
        _ => None,
    });
    spec.fill.iter().chain(stack).collect()
}

/// Rewrite every paint (own fill and stroke, and each stack entry).
pub fn map_paints(spec: &PathSpec, fill: impl Fn(&PathFill) -> PathFill, stroke: impl Fn(&PathStroke) -> PathStroke) -> PathSpec {
    let appearance = spec.appearance.as_ref().map(|l| {
        l.iter()
            .map(|e| match e {
                AppearanceEntry::Fill { fill: f, hidden } => AppearanceEntry::Fill { fill: fill(f), hidden: *hidden },
                AppearanceEntry::Stroke { stroke: s, hidden } => AppearanceEntry::Stroke { stroke: stroke(s), hidden: *hidden },
                AppearanceEntry::Base => AppearanceEntry::Base,
            })
            .collect()
    });
    PathSpec { fill: spec.fill.as_ref().map(&fill), stroke: spec.stroke.as_ref().map(&stroke), appearance, ..spec.clone() }
}

/// A stack entry made plain and well-formed: strokes are plain, with no
/// brush; global swatch links stay on the shape's own paint only.
pub fn normalize_entry(e: &AppearanceEntry) -> AppearanceEntry {
    match e {
        AppearanceEntry::Stroke { stroke, hidden } => {
            let mut s = PathStroke { kind: Some(StrokeKind::Plain), brush: None, ..stroke.clone() };
            s.extra.remove("swatch");
            AppearanceEntry::Stroke { stroke: s, hidden: *hidden }
        }
        AppearanceEntry::Fill { fill, hidden } => {
            let mut f = fill.clone();
            f.extra.remove("swatch");
            AppearanceEntry::Fill { fill: f, hidden: *hidden }
        }
        AppearanceEntry::Base => AppearanceEntry::Base,
    }
}

/// The shape with `list` as its stack; a list with nothing but `Base` removes
/// the field, so the shape saves as before.
pub fn with_appearance(spec: &PathSpec, list: &[AppearanceEntry]) -> PathSpec {
    let extras = list.iter().any(|e| !matches!(e, AppearanceEntry::Base));
    PathSpec { appearance: extras.then(|| list.iter().map(normalize_entry).collect()), ..spec.clone() }
}

/// The stack as the Appearance panel lists it: the stored list, with `Base`
/// on top when it is not in it.
pub fn stack_of(spec: &PathSpec) -> Vec<AppearanceEntry> {
    let mut list = spec.appearance.clone().unwrap_or_default();
    if !list.iter().any(|e| matches!(e, AppearanceEntry::Base)) {
        list.push(AppearanceEntry::Base);
    }
    list
}

/// Expand Appearance: the parts as separate shapes, bottom first. The shape's
/// own paint keeps its id (so links to it hold); the others get none. A
/// Roughen or Distort becomes real points (live corners stay live only without one); a
/// drop shadow belongs to the whole stack, so the parts go out without it.
pub fn expand_appearance(spec: &PathSpec) -> Vec<PathSpec> {
    let baked = if crate::effects::reshapes(spec) { crate::corners::bake_corners(spec).into_owned() } else { spec.clone() };
    if !splits(&baked) {
        return vec![baked];
    }
    parts(&crate::effects::without_shadow(&baked))
        .into_iter()
        .filter(|(p, _)| p.fill.is_some() || p.stroke.is_some())
        .map(|(p, own)| {
            // A see-through brush stroke's pieces were opaque in its group.
            let opacity = match p.head {
                HeadRole::Art { opacity, .. } if opacity < 1.0 => Some(p.look_opacity() * f64::from(opacity)),
                _ => p.opacity,
            };
            if own { p } else { PathSpec { id: None, symbol: None, head: HeadRole::None, opacity, ..p } }
        })
        .collect()
}

/// Whether Expand Appearance changes the shape (a stack, arrowheads, a
/// brush, a Roughen or a Distort).
pub fn can_expand(spec: &PathSpec) -> bool {
    splits(spec) || crate::effects::reshapes(spec)
}

/// Whether Expand Appearance drops the shape's drop shadow (it has a stack).
pub fn expand_drops_shadow(spec: &PathSpec) -> bool {
    splits(spec) && crate::effects::shadow_of(spec).is_some()
}
