//! Transform Again (Illustrator's Object ▸ Transform ▸ Transform Again,
//! Ctrl+D; happypaint `engine/vector/transform-again.ts`, v0.252.11). The
//! last transform of the selection is remembered and repeated on whatever
//! is selected now.
//!
//! A move repeats as the same distance. A scale or a turn repeats about the
//! same point of the *current* selection's box as it used on the old one,
//! found as the map's fixed point, so only the map and the box it was
//! applied to need remembering.

use crate::select::Box2;
use crate::transform_each::TransformEachOptions;
use onepaint_stroke::bezier::Affine;

/// The last transform, as Ctrl+D repeats it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AgainStep {
    /// A drag move, handle scale or turn; `copy` for an Alt-drag copy.
    Map { map: Affine, bx: Box2, copy: bool },
    /// Transform Each with its options and its random seed.
    Each { options: TransformEachOptions, seed: u32, copy: bool },
}

const EPS: f64 = 1e-9;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

/// True when the map changes nothing.
pub fn is_identity_map(m: &Affine) -> bool {
    near(m.a, 1.0) && near(m.b, 0.0) && near(m.c, 0.0) && near(m.d, 1.0) && near(m.e, 0.0) && near(m.f, 0.0)
}

/// Where `p` on the old box sits on the new one: the same fraction of its
/// size. A box with no size keeps the offset instead.
fn carry(p: f64, o0: f64, s0: f64, o1: f64, s1: f64) -> f64 {
    if s0 > EPS { o1 + (p - o0) / s0 * s1 } else { o1 + (p - o0) }
}

/// The map that repeats `m` (applied to a selection boxed `was`) on one
/// boxed `now` (`againMap`): the same linear part, the fixed point carried
/// to the same place on the new box.
pub fn again_map(m: &Affine, was: Box2, now: Box2) -> Affine {
    let Affine { a, b, c, d, .. } = *m;
    if near(a, 1.0) && near(b, 0.0) && near(c, 0.0) && near(d, 1.0) {
        return *m;
    }
    // Diagonal (every handle scale): each axis on its own.
    if near(b, 0.0) && near(c, 0.0) {
        let axis = |l: f64, t: f64, o0: f64, s0: f64, o1: f64, s1: f64| {
            if near(l, 1.0) {
                return t;
            }
            carry(t / (1.0 - l), o0, s0, o1, s1) * (1.0 - l)
        };
        return Affine { a, b, c, d, e: axis(a, m.e, was[0], was[2], now[0], now[2]), f: axis(d, m.f, was[1], was[3], now[1], now[3]) };
    }
    // General: solve (I − L)·p = t for the fixed point.
    let (i00, i01, i10, i11) = (1.0 - a, -c, -b, 1.0 - d);
    let det = i00 * i11 - i01 * i10;
    if det.abs() > 1e-9 {
        let fx = (i11 * m.e - i01 * m.f) / det;
        let fy = (-i10 * m.e + i00 * m.f) / det;
        let px = carry(fx, was[0], was[2], now[0], now[2]);
        let py = carry(fy, was[1], was[3], now[1], now[3]);
        return Affine { a, b, c, d, e: px - (a * px + c * py), f: py - (b * px + d * py) };
    }
    // No single fixed point (a reflection with a slide): the centre's own
    // move, about the new centre.
    let (cx0, cy0) = (was[0] + was[2] / 2.0, was[1] + was[3] / 2.0);
    let tx = a * cx0 + c * cy0 + m.e - cx0;
    let ty = b * cx0 + d * cy0 + m.f - cy0;
    let (px, py) = (now[0] + now[2] / 2.0, now[1] + now[3] / 2.0);
    Affine { a, b, c, d, e: px - (a * px + c * py) + tx, f: py - (b * px + d * py) + ty }
}
