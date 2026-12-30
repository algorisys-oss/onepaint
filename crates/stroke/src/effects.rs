//! Live effects on a shape (happypaint `engine/vector/effects.ts`, v0.251.0;
//! Illustrator's Drop Shadow and Roughen).
//!
//! `PathSpec::effects` lists effects; absent = none.
//! - **Roughen** changes the outline as drawn: [`crate::corners::geometry_of`]
//!   applies it after live corners, so drawing, export, hit-testing and the
//!   operations that bake the outline see the rough edge, while point editing
//!   keeps the clean points. Deterministic: the same shape, size, detail and
//!   seed give the same edge.
//! - **Drop shadow** is painted under the whole shape (every paint of its
//!   appearance stack at once) by the reader that draws it. Parts handed on
//!   to other readers carry no shadow ([`without_shadow`]).
//!
//! Lengths are document px and scale with the shape ([`affine_effects`]).
//! `blur` is canvas `shadowBlur` at 1:1, a Gaussian of σ = blur / 2.

use serde::{Deserialize, Serialize};

use crate::bezier::{Affine, AnchorKind, Extra, PathAnchor, PathSpec, Pt, Subpath, flatten_subpath};
use crate::envelope::Envelope;
use crate::puppet::Puppet;

fn is_false(b: &bool) -> bool {
    !*b
}

/// One live effect (happypaint `ShapeEffect`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ShapeEffect {
    Roughen {
        /// How far a point may move, document px (each axis).
        size: f64,
        /// Points per 100 px of outline.
        detail: f64,
        /// Smooth points (curves) instead of corners.
        #[serde(default, skip_serializing_if = "is_false")]
        smooth: bool,
        /// Fixed when the effect is added, so the edge never changes by itself.
        seed: f64,
        #[serde(default, skip_serializing_if = "is_false")]
        hidden: bool,
    },
    Shadow {
        /// Offset, document px.
        dx: f64,
        dy: f64,
        /// Softness, document px (σ = blur / 2).
        blur: f64,
        color: [f32; 3],
        opacity: f32,
        #[serde(default, skip_serializing_if = "is_false")]
        hidden: bool,
    },
    /// Distort: the outline bent by a grid ([`crate::envelope`]).
    Envelope(Envelope),
    /// Puppet Warp: the outline bent by pins ([`crate::puppet`]).
    Puppet(Puppet),
    /// An effect this build can't draw (happypaint's `repeat`, or a newer
    /// one), as the file has it, so a save keeps it.
    #[serde(untagged)]
    Other(Extra),
}

/// A roughen that is on and does something.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Roughen {
    pub size: f64,
    pub detail: f64,
    pub smooth: bool,
    pub seed: f64,
}

/// A drop shadow that is on and visible.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub dx: f64,
    pub dy: f64,
    pub blur: f64,
    pub color: [f32; 3],
    pub opacity: f32,
}

pub const ROUGHEN_DEFAULT: Roughen = Roughen { size: 5.0, detail: 10.0, smooth: false, seed: 0.0 };
pub const SHADOW_DEFAULT: Shadow = Shadow { dx: 7.0, dy: 7.0, blur: 5.0, color: [0.0, 0.0, 0.0], opacity: 0.75 };

/// Most points a roughened subpath may have.
const MAX_POINTS: f64 = 4000.0;

/// The shape's roughen, if one is on and does something.
pub fn roughen_of(spec: &PathSpec) -> Option<Roughen> {
    spec.effects.iter().flatten().find_map(|e| match *e {
        ShapeEffect::Roughen { size, detail, smooth, seed, hidden: false } if size > 0.0 && detail > 0.0 => {
            Some(Roughen { size, detail, smooth, seed })
        }
        _ => None,
    })
}

/// The shape's drop shadow, if one is on and visible.
pub fn shadow_of(spec: &PathSpec) -> Option<Shadow> {
    spec.effects.iter().flatten().find_map(|e| match *e {
        ShapeEffect::Shadow { dx, dy, blur, color, opacity, hidden: false } if opacity > 0.0 => {
            Some(Shadow { dx, dy, blur, color, opacity })
        }
        _ => None,
    })
}

fn without(spec: &PathSpec, drop: impl Fn(&ShapeEffect) -> bool) -> PathSpec {
    let rest: Vec<ShapeEffect> = spec.effects.iter().flatten().filter(|e| !drop(e)).cloned().collect();
    PathSpec { effects: (!rest.is_empty()).then_some(rest), ..spec.clone() }
}

/// Does the shape list a drop shadow (on or not)?
pub fn has_shadow_entry(spec: &PathSpec) -> bool {
    spec.effects.iter().flatten().any(|e| matches!(e, ShapeEffect::Shadow { .. }))
}

fn is_repeat_frame(e: &ShapeEffect) -> bool {
    matches!(e, ShapeEffect::Other(x) if x.get("kind").and_then(|k| k.as_str()) == Some("repeat"))
}

/// The map from a repeat's own space to the page, on one of its sources
/// (happypaint v0.264.0). It is stored as an effect but draws nothing.
pub fn repeat_frame_of(spec: &PathSpec) -> Option<Affine> {
    spec.effects.iter().flatten().filter(|e| is_repeat_frame(e)).find_map(|e| {
        let ShapeEffect::Other(x) = e else { return None };
        let m = Affine::deserialize(x.get("frame")?).ok()?;
        let det = m.a * m.d - m.b * m.c;
        ([m.a, m.b, m.c, m.d, m.e, m.f].iter().all(|v| v.is_finite()) && det.abs() > 1e-9).then_some(m)
    })
}

/// The shape as a repeat's source, in the space `frame` maps to the page.
pub fn with_repeat_frame(spec: &PathSpec, frame: &Affine) -> PathSpec {
    let mut out = without_repeat_frame(spec);
    let mut e = Extra::default();
    e.insert("kind".into(), "repeat".into());
    e.insert("frame".into(), serde_json::to_value(frame).unwrap_or_default());
    out.effects.get_or_insert_default().push(ShapeEffect::Other(e));
    out
}

/// The shape without its repeat frame.
pub fn without_repeat_frame(spec: &PathSpec) -> PathSpec {
    without(spec, is_repeat_frame)
}

/// The shape without its drop shadow.
pub fn without_shadow(spec: &PathSpec) -> PathSpec {
    without(spec, |e| matches!(e, ShapeEffect::Shadow { .. }))
}

/// Does an effect change the outline as drawn (Roughen, Distort or Puppet Warp)?
pub fn reshapes(spec: &PathSpec) -> bool {
    roughen_of(spec).is_some() || crate::envelope::envelope_of(spec).is_some() || crate::puppet::puppet_of(spec).is_some()
}

/// The shape without its Roughen, Distort and Puppet Warp (after the outline was made real).
pub fn without_reshaping(spec: &PathSpec) -> PathSpec {
    without(spec, |e| matches!(e, ShapeEffect::Roughen { .. } | ShapeEffect::Envelope(_) | ShapeEffect::Puppet(_)))
}

/// The shape without its Distort.
pub fn without_envelope(spec: &PathSpec) -> PathSpec {
    without(spec, |e| matches!(e, ShapeEffect::Envelope(_)))
}

/// The shape bent by `env` instead of any Distort it had.
pub fn with_envelope(spec: &PathSpec, env: &Envelope) -> PathSpec {
    let mut out = without_envelope(spec);
    out.effects.get_or_insert_default().push(ShapeEffect::Envelope(env.clone()));
    out
}

/// The shape without its Puppet Warp.
pub fn without_puppet(spec: &PathSpec) -> PathSpec {
    without(spec, |e| matches!(e, ShapeEffect::Puppet(_)))
}

/// The shape bent by `warp` instead of any Puppet Warp it had.
pub fn with_puppet(spec: &PathSpec, warp: &Puppet) -> PathSpec {
    let mut out = without_puppet(spec);
    out.effects.get_or_insert_default().push(ShapeEffect::Puppet(warp.clone()));
    out
}

/// How far the drawn paint can reach past the stored points because of a
/// roughen (it moves points by up to `size` on each axis).
pub fn roughen_pad(spec: &PathSpec) -> f64 {
    roughen_of(spec).map_or(0.0, |r| r.size * std::f64::consts::SQRT_2)
}

/// mulberry32: the same seed, the same sequence (bit-exact with happypaint).
pub fn rng(seed: u32) -> impl FnMut() -> f64 {
    let mut a = seed;
    move || {
        a = a.wrapping_add(0x6d2b_79f5);
        let mut t = a;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }
}

/// JavaScript `x | 0` for a finite number.
fn to_int32(x: f64) -> i32 {
    if !x.is_finite() {
        return 0;
    }
    (x.trunc().rem_euclid(4_294_967_296.0) as u64 as u32) as i32
}

/// Points evenly spaced along a polyline (closed: no repeat of the start).
fn resample(pts: &[Pt], closed: bool, n: usize) -> Vec<Pt> {
    let ring: Vec<Pt> = if closed { pts.iter().copied().chain(pts.first().copied()).collect() } else { pts.to_vec() };
    let mut cum = vec![0.0];
    for i in 1..ring.len() {
        cum.push(cum[i - 1] + (ring[i][0] - ring[i - 1][0]).hypot(ring[i][1] - ring[i - 1][1]));
    }
    let l = cum[cum.len() - 1];
    let count = if closed { n } else { n + 1 };
    let mut out = Vec::with_capacity(count);
    let mut j = 1;
    for i in 0..count {
        let s = l * i as f64 / n as f64;
        while j < ring.len() - 1 && cum[j] < s {
            j += 1;
        }
        let seg = if cum[j] - cum[j - 1] != 0.0 { cum[j] - cum[j - 1] } else { 1.0 };
        let t = ((s - cum[j - 1]) / seg).clamp(0.0, 1.0);
        out.push([ring[j - 1][0] + (ring[j][0] - ring[j - 1][0]) * t, ring[j - 1][1] + (ring[j][1] - ring[j - 1][1]) * t]);
    }
    out
}

/// One subpath roughened: resampled to `detail` points per 100 px, each
/// point moved by up to `size` on each axis.
pub fn roughen_subpath(sub: &Subpath, e: &Roughen, index: usize) -> Subpath {
    if sub.anchors.len() < 2 {
        return sub.clone();
    }
    let flat = flatten_subpath(sub, 1.0);
    if flat.len() < 2 {
        return sub.clone();
    }
    let d = |a: Pt, b: Pt| (b[0] - a[0]).hypot(b[1] - a[1]);
    let mut l: f64 = flat.windows(2).map(|w| d(w[0], w[1])).sum();
    if sub.closed {
        l += d(flat[flat.len() - 1], flat[0]);
    }
    if l.is_nan() || l <= 0.0 {
        return sub.clone();
    }
    let n = (l * e.detail / 100.0).round().min(MAX_POINTS).max(if sub.closed { 3.0 } else { 1.0 }) as usize;
    let pts = resample(&flat, sub.closed, n);
    let seed = (to_int32(e.seed).wrapping_mul(2_654_435_761_u32 as i32) ^ (index as i32 + 1).wrapping_mul(40503)) as u32;
    let mut rand = rng(seed);
    let moved: Vec<Pt> = pts
        .iter()
        .map(|p| {
            let x = p[0] + (rand() * 2.0 - 1.0) * e.size;
            let y = p[1] + (rand() * 2.0 - 1.0) * e.size;
            [x, y]
        })
        .collect();
    let m = moved.len();
    let anchors = (0..m)
        .map(|i| {
            let p = moved[i];
            let corner = PathAnchor { x: p[0], y: p[1], kind: AnchorKind::Corner, ..Default::default() };
            if !e.smooth {
                return corner;
            }
            // Catmull-Rom handles through the neighbours (an open path's ends keep none).
            let (prev, next) = if sub.closed {
                (Some(moved[(i + m - 1) % m]), Some(moved[(i + 1) % m]))
            } else {
                (i.checked_sub(1).map(|k| moved[k]), moved.get(i + 1).copied())
            };
            let (Some(prev), Some(next)) = (prev, next) else { return corner };
            let (tx, ty) = ((next[0] - prev[0]) / 6.0, (next[1] - prev[1]) / 6.0);
            PathAnchor { kind: AnchorKind::Smooth, in_x: Some(-tx), in_y: Some(-ty), out_x: Some(tx), out_y: Some(ty), ..corner }
        })
        .collect();
    Subpath { anchors, closed: sub.closed }
}

/// `subs` roughened by `e`.
pub fn roughen_subpaths(subs: &[Subpath], e: &Roughen) -> Vec<Subpath> {
    subs.iter().enumerate().map(|(i, s)| roughen_subpath(s, e, i)).collect()
}

/// Move the affine map stored under `key` with its shape. One that doesn't
/// read is left alone.
pub(crate) fn carry_map(o: &mut Extra, key: &str, m: &Affine) {
    let Some(v) = o.get_mut(key) else { return };
    if let Ok(t) = Affine::deserialize(&*v)
        && let Ok(moved) = serde_json::to_value(m.then_after(&t))
    {
        *v = moved;
    }
}

/// An effect this build can't draw, moved with its shape. `puppet` and
/// `repeat` hold a `frame` (effect space to the page; `affinePuppet`). A
/// kind nobody knows is left as it is.
fn carry_other(o: &Extra, m: &Affine) -> Extra {
    let mut o = o.clone();
    let kind = o.get("kind").and_then(|k| k.as_str()).unwrap_or_default();
    if matches!(kind, "puppet" | "repeat") {
        carry_map(&mut o, "frame", m);
    }
    o
}

/// Effects under an affine map: lengths scale by k = √|det|, the shadow's
/// offset takes the linear map.
pub fn affine_effects(list: &[ShapeEffect], m: &Affine) -> Vec<ShapeEffect> {
    let k = (m.a * m.d - m.b * m.c).abs().sqrt();
    list.iter()
        .map(|e| match e.clone() {
            ShapeEffect::Roughen { size, detail, smooth, seed, hidden } => {
                ShapeEffect::Roughen { size: size * k, detail, smooth, seed, hidden }
            }
            ShapeEffect::Shadow { dx, dy, blur, color, opacity, hidden } => {
                ShapeEffect::Shadow { dx: m.a * dx + m.c * dy, dy: m.b * dx + m.d * dy, blur: blur * k, color, opacity, hidden }
            }
            ShapeEffect::Envelope(e) => ShapeEffect::Envelope(e.affine(m)),
            ShapeEffect::Puppet(e) => ShapeEffect::Puppet(e.affine(m)),
            ShapeEffect::Other(o) => ShapeEffect::Other(carry_other(&o, m)),
        })
        .collect()
}

/// The drop shadow as a shape (for writers that cannot blur, i.e. PDF): the
/// shape moved by the offset, every paint in the shadow's colour and
/// opacity. Sharp-edged.
pub fn shadow_copy(spec: &PathSpec) -> Option<PathSpec> {
    let sh = shadow_of(spec)?;
    let moved = crate::bezier::affine(&without_shadow(spec), &Affine { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: sh.dx, f: sh.dy });
    Some(crate::appearance::map_paints(
        &moved,
        |f| {
            let mut out = crate::bezier::PathFill { color: sh.color, opacity: f.opacity * sh.opacity, gradient: None, ..f.clone() };
            out.extra.remove("swatch");
            out
        },
        |s| {
            if s.is_plain() {
                crate::bezier::PathStroke { color: sh.color, opacity: s.opacity * sh.opacity, ..s.clone() }
            } else {
                s.clone()
            }
        },
    ))
}
