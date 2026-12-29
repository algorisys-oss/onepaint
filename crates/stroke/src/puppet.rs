//! Puppet Warp (happypaint `engine/vector/puppet.ts`, v0.263.0;
//! Illustrator's Puppet Warp): pins on a shape bend it like a sheet of
//! rubber, as a live effect. Each pin carries the shape near it and one left
//! alone holds its part still.
//!
//! The map is rigid moving least squares (Schaefer, McPhail and Warren,
//! "Image Deformation Using Moving Least Squares", 2006): every point takes
//! the turn and move that best fit the pins, each weighing one over its
//! squared distance. Pins land exactly where they are put, one pin only
//! moves the shape, and pins not moved change nothing. With `stretch` it may
//! scale too. The map knows space, not the outline, so two arms close
//! together move together.
//!
//! Pins live in the effect's own space, which `frame` maps to the page, so a
//! warped shape takes any affine map exactly. [`crate::corners::geometry_of`]
//! applies it last, after any Distort. Shapes warped together share one pin
//! set (the same `group`).

use serde::{Deserialize, Serialize};

use crate::bezier::{Affine, Extra, PathSpec, Pt, Subpath};
use crate::effects::ShapeEffect;
use crate::envelope::warp_subpath;

/// Most pins one warp may hold.
pub const MAX_PINS: usize = 64;

fn is_false(b: &bool) -> bool {
    !*b
}

/// One pin, in the effect's own space.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pin {
    /// Where it was put on the unwarped shape.
    pub x: f64,
    pub y: f64,
    /// Where it is now.
    pub tx: f64,
    pub ty: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Puppet {
    /// The effect's space to the page (the identity when made).
    pub frame: Affine,
    pub pins: Vec<Pin>,
    /// The warp may scale as well as bend.
    #[serde(default, skip_serializing_if = "is_false")]
    pub stretch: bool,
    /// Shapes warped together share it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
    /// Keys onepaint does not model, kept for the round trip.
    #[serde(flatten)]
    pub extra: Extra,
}

/// The shape's warp, if one is on, usable and has pins.
pub fn puppet_of(spec: &PathSpec) -> Option<&Puppet> {
    stored_puppet(spec).filter(|e| !e.hidden && !e.pins.is_empty())
}

/// The shape's warp, shown or hidden, even with no pins (for editing).
pub fn stored_puppet(spec: &PathSpec) -> Option<&Puppet> {
    spec.effects.iter().flatten().find_map(|e| match e {
        ShapeEffect::Puppet(e) if e.valid() => Some(e),
        _ => None,
    })
}

/// Where `v` goes, in the pins' space.
pub fn map_point(pins: &[Pin], v: Pt, stretch: bool) -> Pt {
    if pins.is_empty() {
        return v;
    }
    let weight = |p: &Pin| 1.0 / ((p.x - v[0]).powi(2) + (p.y - v[1]).powi(2));
    let (mut sw, mut p0, mut q0) = (0.0, [0.0; 2], [0.0; 2]);
    for p in pins {
        let w = weight(p);
        // On a pin: exactly where the pin is now.
        if w > 1e12 {
            return [p.tx, p.ty];
        }
        sw += w;
        p0 = [p0[0] + w * p.x, p0[1] + w * p.y];
        q0 = [q0[0] + w * p.tx, q0[1] + w * p.ty];
    }
    let ([px, py], [qx, qy]) = (p0.map(|c| c / sw), q0.map(|c| c / sw));
    let (mut dot, mut cross, mut size) = (0.0, 0.0, 0.0);
    for p in pins {
        let w = weight(p);
        let (ax, ay, bx, by) = (p.x - px, p.y - py, p.tx - qx, p.ty - qy);
        dot += w * (ax * bx + ay * by);
        cross += w * (ax * by - ay * bx);
        size += w * (ax * ax + ay * ay);
    }
    let len = dot.hypot(cross);
    // One pin, or all on one spot: no turn to find, only the move.
    let (c, s) = if len > 1e-12 {
        let k = if stretch && size > 1e-12 { 1.0 / size } else { 1.0 / len };
        (dot * k, cross * k)
    } else {
        (1.0, 0.0)
    };
    let (dx, dy) = (v[0] - px, v[1] - py);
    [c * dx - s * dy + qx, s * dx + c * dy + qy]
}

impl Puppet {
    /// Can it be used: finite numbers, a frame with an inverse, not too many
    /// pins?
    pub fn valid(&self) -> bool {
        let f = &self.frame;
        [f.a, f.b, f.c, f.d, f.e, f.f].iter().all(|v| v.is_finite())
            && (f.a * f.d - f.b * f.c).abs() >= 1e-9
            && self.pins.len() <= MAX_PINS
            && self.pins.iter().all(|p| [p.x, p.y, p.tx, p.ty].iter().all(|v| v.is_finite()))
    }

    fn to_own(&self) -> Affine {
        self.frame.inverse().unwrap_or_default()
    }

    /// The warp as a map of the page.
    pub fn mapper(&self) -> impl Fn(Pt) -> Pt + '_ {
        let inv = self.to_own();
        move |p| self.frame.apply(map_point(&self.pins, inv.apply(p), self.stretch))
    }

    /// Under an affine map of the shape: the frame takes it, so the warped
    /// shape takes exactly the same map.
    pub fn affine(&self, m: &Affine) -> Self {
        Self { frame: m.then_after(&self.frame), ..self.clone() }
    }

    /// Where the pins are now, on the page.
    pub fn at(&self) -> Vec<Pt> {
        self.pins.iter().map(|p| self.frame.apply([p.tx, p.ty])).collect()
    }

    /// The point of the unwarped shape, in the pins' space, that the warp
    /// puts at `goal` (same space): Newton's method, from `goal` and from
    /// where the nearest pin says it came from.
    fn unwarp(&self, goal: Pt) -> Pt {
        let miss = |r: Pt| {
            let f = map_point(&self.pins, r, self.stretch);
            [goal[0] - f[0], goal[1] - f[1]]
        };
        let size = |d: Pt| d[0].hypot(d[1]);
        const NEAR: f64 = 1e-6;
        let search = |mut r: Pt| {
            let mut d = miss(r);
            for _ in 0..40 {
                if size(d) < NEAR {
                    break;
                }
                const H: f64 = 1e-4;
                let slope = |a: Pt, b: Pt| [(a[0] - b[0]) / (2.0 * H), (a[1] - b[1]) / (2.0 * H)];
                let x = slope(miss([r[0] - H, r[1]]), miss([r[0] + H, r[1]]));
                let y = slope(miss([r[0], r[1] - H]), miss([r[0], r[1] + H]));
                let map = Affine { a: x[0], b: x[1], c: y[0], d: y[1], e: 0.0, f: 0.0 };
                let step = map.inverse().map_or(d, |i| i.apply(d));
                // Shorter steps until one gets nearer.
                let better = (0..20).map(|k| 0.5_f64.powi(k)).find_map(|t| {
                    let next = [r[0] + step[0] * t, r[1] + step[1] * t];
                    let left = miss(next);
                    (size(left) < size(d)).then_some((next, left))
                });
                let Some(b) = better else { break };
                (r, d) = b;
            }
            (r, size(d))
        };
        let nearest = self.pins.iter().min_by(|a, b| {
            let far = |p: &Pin| size([p.tx - goal[0], p.ty - goal[1]]);
            far(a).total_cmp(&far(b))
        });
        let first = search(goal);
        if first.1 < NEAR {
            return first.0;
        }
        let second = nearest.map(|p| search([goal[0] + p.x - p.tx, goal[1] + p.y - p.ty]));
        second.filter(|s| s.1 < first.1).unwrap_or(first).0
    }

    /// One more pin at `at` (the page), where the shape is drawn now, so it
    /// does not move. `None` at the limit.
    pub fn with_pin(&self, at: Pt) -> Option<Self> {
        if self.pins.len() >= MAX_PINS {
            return None;
        }
        let now = self.to_own().apply(at);
        let rest = self.unwarp(now);
        let mut out = self.clone();
        out.pins.push(Pin { x: rest[0], y: rest[1], tx: now[0], ty: now[1] });
        Some(out)
    }

    /// Pin `k` moved to `at` (the page).
    pub fn with_pin_at(&self, k: usize, at: Pt) -> Self {
        let mut out = self.clone();
        if let Some(p) = out.pins.get_mut(k) {
            [p.tx, p.ty] = self.to_own().apply(at);
        }
        out
    }

    pub fn without_pin(&self, k: usize) -> Self {
        let mut out = self.clone();
        if k < out.pins.len() {
            out.pins.remove(k);
        }
        out
    }

    /// Every pin back where it was put: the shape unbent, the pins kept.
    pub fn reset(&self) -> Self {
        let pins = self.pins.iter().map(|p| Pin { tx: p.x, ty: p.y, ..*p }).collect();
        Self { pins, ..self.clone() }
    }

    /// A grid over `[x, y, w, h]` (the unwarped shapes' box) bent by the
    /// warp, eight cells on its long side.
    pub fn lines(&self, [x, y, w, h]: [f64; 4]) -> Vec<Vec<Pt>> {
        const CELLS: f64 = 8.0;
        const SAMPLES: usize = 24;
        let map = self.mapper();
        let long = w.max(h).max(1e-6);
        let cells = |side: f64| (CELLS * side / long).round().max(1.0) as usize;
        let at = |u: f64, v: f64| map([x + u * w, y + v * h]);
        let t = |k: usize| k as f64 / SAMPLES as f64;
        let (rows, cols) = (cells(h), cells(w));
        let across = (0..=rows).map(|i| (0..=SAMPLES).map(|k| at(t(k), i as f64 / rows as f64)).collect());
        let down = (0..=cols).map(|j| (0..=SAMPLES).map(|k| at(j as f64 / cols as f64, t(k))).collect());
        across.chain(down).collect()
    }
}

/// `subs` bent by a valid warp.
pub fn puppet_subpaths(subs: &[Subpath], e: &Puppet) -> Vec<Subpath> {
    let map = e.mapper();
    subs.iter().map(|s| warp_subpath(s, &map, false)).collect()
}
