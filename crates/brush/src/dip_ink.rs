//! Dip ink: an ink nib that has to be dipped (happypaint `brush/dip-ink.ts`,
//! v0.256.0). The nib holds a load of ink (`level`, 1 = just dipped). Every
//! dab uses some, more for a wide mark than for a hairline. As it runs low
//! the line pales, and near empty it breaks into a faint dry scratch, which
//! never stops completely.

use onepaint_stroke::Mulberry32;
use serde::{Deserialize, Serialize};

/// The ink a stroke starts with and how much a dip holds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DipInk {
    /// Full-width strokes per dip (see [`INK_STROKE_PX`]).
    pub per_dip: f64,
    /// Ink on the nib, 0..1.
    pub level: f64,
}

impl DipInk {
    /// Values in range; a bad level counts as full.
    pub fn coerced(self) -> Self {
        let level = if self.level.is_finite() { self.level.clamp(0.0, 1.0) } else { 1.0 };
        Self { per_dip: coerce_per_dip(self.per_dip), level }
    }
}

/// This many document px at the brush's full size are one stroke's worth.
pub const INK_STROKE_PX: f64 = 1000.0;
pub const PER_DIP_MIN: f64 = 1.0;
pub const PER_DIP_MAX: f64 = 20.0;
pub const PER_DIP_DEFAULT: f64 = 2.5;
/// Below this level the line starts to pale.
pub const INK_PALE_FROM: f64 = 0.4;
/// Below this level the line breaks up into a dry scratch.
pub const INK_DRY_FROM: f64 = 0.15;
/// The faintest an empty nib draws (flow factor).
pub const INK_FLOOR: f64 = 0.35;
/// Length (doc px) of one step of the dry-streak noise.
pub const DRY_STREAK_PX: f64 = 7.0;

fn smooth(t: f64) -> f64 {
    let c = t.clamp(0.0, 1.0);
    c * c * (3.0 - 2.0 * c)
}

pub fn coerce_per_dip(v: f64) -> f64 {
    if v.is_finite() { v.clamp(PER_DIP_MIN, PER_DIP_MAX) } else { PER_DIP_DEFAULT }
}

/// Smooth 1-D noise along the stroke (0..1), drawn from the stroke's seeded
/// RNG as it moves forward, so a replayed stroke scratches the same way.
#[derive(Clone, Debug)]
pub struct DryStreak {
    base: f64,
    a: f64,
    b: f64,
}

impl DryStreak {
    pub fn new(rng: &mut Mulberry32) -> Self {
        let a = rng.next_f64();
        Self { base: 0.0, a, b: rng.next_f64() }
    }

    /// The noise at `dist` (doc px), which never shrinks.
    pub fn at(&mut self, dist: f64, rng: &mut Mulberry32) -> f64 {
        let u = dist.max(0.0) / DRY_STREAK_PX;
        let cell = u.floor();
        // The catch-up is capped.
        for _ in 0..(cell - self.base).clamp(0.0, 64.0) as u32 {
            self.a = self.b;
            self.b = rng.next_f64();
        }
        self.base = self.base.max(cell);
        self.a + (self.b - self.a) * smooth(u - self.base)
    }
}

/// A dab's flow and size factors for the ink left. `streak` matters only once
/// the nib is dry, where it gates the line into runs of specks and gaps.
pub fn ink_factors(level: f64, streak: f64) -> (f64, f64) {
    let l = if level.is_finite() { level.clamp(0.0, 1.0) } else { 1.0 };
    if l >= INK_PALE_FROM {
        return (1.0, 1.0);
    }
    let mut flow = INK_FLOOR + (1.0 - INK_FLOOR) * smooth(l / INK_PALE_FROM);
    let mut size = 1.0;
    if l < INK_DRY_FROM {
        let dry = 1.0 - l / INK_DRY_FROM;
        // The gate rises as the nib empties, so the gaps grow longer.
        let gate = 0.75 * dry - 0.1;
        flow *= 0.05 + 0.95 * smooth((streak - gate) / 0.15 + 0.5);
        size = 1.0 - 0.35 * dry;
    }
    (flow.max(0.02), size)
}

/// Ink a dab uses: the distance it covers × its width against the brush's
/// full one. A hairline sips it, but still empties the nib in the end.
pub fn ink_use(dist: f64, radius: f64, brush_size: f64, per_dip: f64) -> f64 {
    if dist.is_nan() || dist <= 0.0 {
        return 0.0;
    }
    let width = (radius / (brush_size / 2.0).max(0.5)).clamp(0.15, 1.5);
    dist * width / (coerce_per_dip(per_dip) * INK_STROKE_PX)
}

/// The manga nibs that are dip pens (not the Millipen, a fineliner).
const MANGA_DIP_NIBS: [&str; 4] = ["manga-g-pen", "manga-maru-pen", "manga-kabura-pen", "manga-school-pen"];

/// Is this built-in brush an ink nib: the Ink category, or a manga dip pen?
pub fn is_ink_brush(id: &str) -> bool {
    MANGA_DIP_NIBS.contains(&id) || crate::preset::builtin().iter().any(|p| p.id == id && p.category == "Ink")
}
