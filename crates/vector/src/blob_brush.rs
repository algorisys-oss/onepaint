//! Blob Brush and pen pressure on the vector Pencil (happypaint
//! `vector/blob-brush.ts`, v0.252.15 / v0.253.0).
//!
//! Pressure: the Pencil keeps each point's pen pressure. When it varied, a
//! Plain stroke gets a width profile (`stroke.widths`, as the Width tool
//! makes): pressure 0.5 is the stroke's own weight, so a mouse (always 0.5)
//! draws as before and a pen can taper. A Brush stroke keeps the pressure
//! itself (`stroke.pressure`).
//!
//! Blob Brush: a freehand stroke becomes a filled shape, the outline of the
//! stroke at its width with round ends. On release it merges with the
//! shapes it overlaps that are painted the same way (same fill colour and
//! opacity, no stroke, no effects, not in a group), so painting over a blob
//! grows it. A shape of another colour on top stops the merge below it, and
//! a shape is never merged when that would lift it over something drawn
//! above it that it overlaps.

use crate::offset::outline_stroke_specs;
use crate::pathfinder::{MultiPoly, area, intersect, multi_poly_to_subpaths, spec_area, union};
use crate::tree::{VectorNode, reconcile_tree};
use crate::widths::locate_on_stroke;
use onepaint_stroke::bezier::{LineCap, LineJoin, PathFill, PathSpec, PathStroke, PressurePoint, Pt, StrokeKind, Subpath, WidthPoint};
use onepaint_stroke::width_profile::MAX_WIDTH_POINTS;
use std::collections::{HashMap, HashSet};

/// Pressure that varies less than this over a stroke counts as flat.
const FLAT: f64 = 0.08;
/// Floor for a Brush stroke's pressure, so the lightest touch still marks.
const MIN_PRESSURE: f64 = 0.05;

/// Width multiplier for a pen pressure: 0.5 → 1 (the stroke's weight).
pub fn pressure_mul(p: f64) -> f64 {
    (2.0 * p).clamp(0.1, 2.0)
}

fn round_to(v: f64, places: i32) -> f64 {
    let k = 10f64.powi(places);
    (v * k).round() / k
}

/// The pressures recorded at `raw` (drawing order) as points along the
/// fitted subpath: each sample is projected onto it, so a closed path
/// rotated to start at a corner still lines up. `None` when the pressure
/// was flat (a mouse, or a finger).
pub fn pressure_profile(raw: &[Pt], pressures: &[f64], fitted: &Subpath) -> Option<Vec<PressurePoint>> {
    let n = raw.len().min(pressures.len());
    if n < 2 {
        return None;
    }
    let ps: Vec<f64> = pressures[..n].iter().map(|&p| if p.is_finite() { p.clamp(0.0, 1.0) } else { 0.5 }).collect();
    let (lo, hi) = ps.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), &p| (l.min(p), h.max(p)));
    if hi - lo < FLAT {
        return None;
    }
    // A little smoothing: a pen's pressure jitters from sample to sample.
    let sm: Vec<f64> = (0..n)
        .map(|i| {
            let w = &ps[i.saturating_sub(2)..(i + 3).min(n)];
            w.iter().sum::<f64>() / w.len() as f64
        })
        .collect();
    let mut cum = vec![0.0];
    for i in 1..n {
        cum.push(cum[i - 1] + (raw[i][0] - raw[i - 1][0]).hypot(raw[i][1] - raw[i - 1][1]));
    }
    let l = cum[n - 1];
    if l.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
        return None;
    }
    let k = ((l / 24.0).round() as usize + 1).clamp(3, 24);
    let probe = PathSpec { subpaths: vec![fitted.clone()], ..Default::default() };
    let mut out: Vec<PressurePoint> = Vec::with_capacity(k);
    let mut j = 0;
    for s in 0..k {
        let at = l * s as f64 / (k - 1) as f64;
        while j < n - 2 && cum[j + 1] < at {
            j += 1;
        }
        let seg = cum[j + 1] - cum[j];
        let seg = if seg == 0.0 { 1.0 } else { seg };
        let u = ((at - cum[j]) / seg).clamp(0.0, 1.0);
        let p = [raw[j][0] + (raw[j + 1][0] - raw[j][0]) * u, raw[j][1] + (raw[j + 1][1] - raw[j][1]) * u];
        let pr = sm[j] + (sm[j + 1] - sm[j]) * u;
        // The ends of an open path are its ends, whatever the projection says.
        let t = if !fitted.closed && s == 0 {
            0.0
        } else if !fitted.closed && s == k - 1 {
            1.0
        } else {
            locate_on_stroke(&probe, p).map_or(at / l, |spot| spot.t)
        };
        out.push(PressurePoint { t, p: pr });
    }
    out.sort_by(|a, b| a.t.total_cmp(&b.t));
    let mut dedup: Vec<PressurePoint> = Vec::new();
    for q in out {
        match dedup.last_mut() {
            Some(last) if q.t - last.t < 0.01 => last.p = last.p.max(q.p),
            _ => dedup.push(PressurePoint { t: round_to(q.t, 4), p: round_to(q.p, 3) }),
        }
    }
    dedup.truncate(MAX_WIDTH_POINTS);
    Some(dedup)
}

/// For a Brush stroke: the profile with a floor, so the lightest touch
/// still leaves a mark.
pub fn brush_pressure(prof: &[PressurePoint]) -> Vec<PressurePoint> {
    prof.iter().map(|q| PressurePoint { t: q.t, p: round_to(q.p.max(MIN_PRESSURE), 3) }).collect()
}

/// A width profile from the pressures recorded at `raw`, along the fitted
/// subpath. `None` when the pressure was flat.
pub fn pressure_widths(raw: &[Pt], pressures: &[f64], fitted: &Subpath) -> Option<Vec<WidthPoint>> {
    pressure_profile(raw, pressures, fitted)
        .map(|prof| prof.iter().map(|q| WidthPoint { t: q.t, w: round_to(pressure_mul(q.p), 3) }).collect())
}

/// What a blob is painted with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlobPaint {
    /// The brush's diameter, document px.
    pub size: f64,
    /// Straight RGB 0..1.
    pub color: [f32; 3],
    pub opacity: f32,
}

/// The Blob Brush's shape for one stroke along `line`: the outline of a
/// round plain stroke `size` wide (× `widths`), filled with the colour.
/// `None` when there is nothing to fill.
pub fn blob_shape(line: &Subpath, paint: &BlobPaint, widths: Option<Vec<WidthPoint>>) -> Option<PathSpec> {
    if paint.size.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
        return None;
    }
    let stroked = PathSpec {
        subpaths: vec![line.clone()],
        stroke: Some(PathStroke {
            kind: Some(StrokeKind::Plain),
            brush_id: "plain".into(),
            size: paint.size,
            opacity: paint.opacity,
            color: paint.color,
            cap: Some(LineCap::Round),
            join: Some(LineJoin::Round),
            seed: Some(0),
            widths: widths.filter(|w| !w.is_empty()),
            ..Default::default()
        }),
        ..Default::default()
    };
    let shape = outline_stroke_specs(&stroked).pop().filter(|s| !s.subpaths.is_empty())?;
    Some(PathSpec {
        subpaths: shape.subpaths,
        fill: Some(PathFill { color: paint.color, opacity: paint.opacity, ..Default::default() }),
        ..Default::default()
    })
}

fn byte(c: f32) -> u8 {
    (c.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Painted the way a blob is: a flat fill of this colour (to a byte) and
/// opacity, no stroke, gradient, effects, appearance stack or symbol link.
pub fn blob_like(s: &PathSpec, color: [f32; 3], opacity: f32) -> bool {
    let Some(f) = &s.fill else { return false };
    if s.stroke.is_some() || s.hidden || s.locked || s.symbol.is_some() {
        return false;
    }
    if f.gradient.is_some() || s.effects.as_ref().is_some_and(|e| !e.is_empty()) || s.appearance.as_ref().is_some_and(|a| !a.is_empty()) {
        return false;
    }
    (f.opacity - opacity).abs() <= 0.004 && (0..3).all(|i| byte(f.color[i]) == byte(color[i]))
}

type Box = [f64; 4];

fn box_of(mp: &MultiPoly) -> Option<Box> {
    let mut b: Option<Box> = None;
    for p in mp.iter().flatten().flatten() {
        b = Some(match b {
            None => [p[0], p[1], p[0], p[1]],
            Some(b) => [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])],
        });
    }
    b
}

fn boxes_meet(a: &Box, b: &Box) -> bool {
    a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3]
}

/// Do two areas share some area (more than a hair)?
fn overlap(a: &MultiPoly, ab: &Box, b: &MultiPoly, bb: &Box) -> bool {
    boxes_meet(ab, bb) && area(&intersect(&[a, b])).abs() > 0.25
}

/// Shapes at the top level of the layer (not inside a group).
fn top_level_ids(tree: Option<&[VectorNode]>) -> Option<HashSet<&str>> {
    tree.map(|t| t.iter().filter_map(|n| if let VectorNode::Shape { id } = n { Some(id.as_str()) } else { None }).collect())
}

/// What a new blob merges with: the shapes' indices (ascending) and the
/// merged shape.
#[derive(Clone, Debug, PartialEq)]
pub struct BlobMerge {
    pub indices: Vec<usize>,
    pub spec: PathSpec,
}

/// Add new blobs one after another, each merged with what [`blob_merge`]
/// finds (the ones before it too) or put on top. Gives the layer's shapes
/// and the id of the one that holds the first blob.
pub fn add_blobs(paths: &[PathSpec], tree: Option<&[VectorNode]>, blobs: &[PathSpec]) -> (Vec<PathSpec>, Option<String>) {
    let mut paths = paths.to_vec();
    let mut tree = reconcile_tree(tree, &mut paths);
    let mut drawn: Option<String> = None;
    for blob in blobs {
        let (merge, at) = match blob_merge(&paths, tree.as_deref(), blob) {
            Some(m) => {
                let first = drawn.is_none() || m.indices.iter().any(|&i| paths[i].id == drawn);
                let (next, at) = crate::repeat::replace_shapes(&paths, &m.indices, &[m.spec], true);
                paths = next;
                (first, at.first().copied())
            }
            None => {
                paths.push(PathSpec { id: None, ..blob.clone() });
                (drawn.is_none(), Some(paths.len() - 1))
            }
        };
        crate::tree::ensure_shape_ids(&mut paths);
        if merge {
            drawn = at.and_then(|i| paths[i].id.clone());
        }
        tree = reconcile_tree(tree.as_deref(), &mut paths);
    }
    (paths, drawn)
}

/// Where a new blob goes on a layer of `paths` (drawn on top): the shapes
/// it merges with and the merged shape, or `None` to add it as it is.
pub fn blob_merge(paths: &[PathSpec], tree: Option<&[VectorNode]>, blob: &PathSpec) -> Option<BlobMerge> {
    let fill = blob.fill.as_ref()?;
    let blob_area = spec_area(blob);
    let blob_box = box_of(&blob_area)?;
    let top = top_level_ids(tree);
    let mut areas: HashMap<usize, Option<(MultiPoly, Box)>> = HashMap::new();
    let mut area_at = |i: usize| -> Option<(MultiPoly, Box)> {
        areas
            .entry(i)
            .or_insert_with(|| {
                let a = spec_area(&paths[i]);
                box_of(&a).map(|b| (a, b))
            })
            .clone()
    };
    let mut merged: Vec<usize> = Vec::new();
    // Top down: the first shape of another kind the blob covers stops the walk.
    for i in (0..paths.len()).rev() {
        let s = &paths[i];
        let Some((ai, bi)) = area_at(i) else { continue };
        if !overlap(&blob_area, &blob_box, &ai, &bi) {
            continue;
        }
        let in_top = top.as_ref().is_none_or(|t| s.id.as_deref().is_some_and(|id| t.contains(id)));
        if !(blob_like(s, fill.color, fill.opacity) && in_top) {
            break;
        }
        // Lifting it to the topmost merged spot must not put it over a
        // shape between there and here that it overlaps.
        let ceiling = merged.first().copied().unwrap_or(paths.len());
        let blocked =
            (i + 1..ceiling).filter(|j| !merged.contains(j)).any(|j| area_at(j).is_some_and(|(aj, bj)| overlap(&ai, &bi, &aj, &bj)));
        if blocked {
            break;
        }
        merged.push(i);
    }
    let first = *merged.first()?;
    let mut parts: Vec<MultiPoly> = vec![blob_area];
    parts.extend(merged.iter().filter_map(|&i| area_at(i).map(|(a, _)| a)));
    let refs: Vec<&MultiPoly> = parts.iter().collect();
    let joined: MultiPoly = union(&refs).into_iter().filter(|p| p.first().is_some_and(|r| r.len() >= 3)).collect();
    let subpaths = multi_poly_to_subpaths(&joined);
    if subpaths.is_empty() {
        return None;
    }
    // The merged shape keeps the topmost merged shape's id and swatch link.
    let keep = &paths[first];
    merged.sort_unstable();
    Some(BlobMerge {
        indices: merged,
        spec: PathSpec {
            subpaths,
            fill: Some(PathFill {
                color: fill.color,
                opacity: fill.opacity,
                swatch: keep.fill.as_ref().and_then(|f| f.swatch.clone()),
                ..Default::default()
            }),
            id: keep.id.clone(),
            ..Default::default()
        },
    })
}
