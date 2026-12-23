//! Width-profile maths for variable-width plain strokes (happypaint
//! `engine/vector/stroke-width.ts`, v0.248.0). The geometry that draws them
//! is in `onepaint_vector::widths`.

use crate::bezier::{PathStroke, PressurePoint, WidthPoint};

/// The widest a width point may make a stroke (× its size).
pub const MAX_WIDTH_MUL: f64 = 20.0;
/// Most width points one stroke keeps.
pub const MAX_WIDTH_POINTS: usize = 64;

/// Does this stroke draw with a width profile? (Plain strokes only.)
pub fn has_widths(s: Option<&PathStroke>) -> bool {
    s.is_some_and(|s| s.is_plain() && s.widths.as_ref().is_some_and(|w| !w.is_empty()))
}

/// Width points as stored: finite, `t` in 0..1, `w` in 0..MAX_WIDTH_MUL,
/// sorted, one per `t`, at most MAX_WIDTH_POINTS. `None` when nothing is
/// left, or when every point is 1 (the plain stroke).
pub fn clean_widths(list: &[WidthPoint]) -> Option<Vec<WidthPoint>> {
    let mut out: Vec<WidthPoint> = list
        .iter()
        .filter(|p| p.t.is_finite() && p.w.is_finite())
        .map(|p| WidthPoint { t: p.t.clamp(0.0, 1.0), w: p.w.clamp(0.0, MAX_WIDTH_MUL) })
        .collect();
    out.sort_by(|a, b| a.t.total_cmp(&b.t));
    let mut uniq: Vec<WidthPoint> = Vec::with_capacity(out.len());
    for p in out {
        if uniq.last().is_none_or(|q| p.t - q.t > 1e-6) {
            uniq.push(p);
        }
    }
    uniq.truncate(MAX_WIDTH_POINTS);
    (!uniq.is_empty() && !uniq.iter().all(|p| (p.w - 1.0).abs() < 1e-9)).then_some(uniq)
}

/// The width multiplier at `t` (eased between points, held past the ends).
pub fn width_at(ws: &[WidthPoint], t: f64) -> f64 {
    let (Some(first), Some(last)) = (ws.first(), ws.last()) else { return 1.0 };
    if t <= first.t {
        return first.w;
    }
    if t >= last.t {
        return last.w;
    }
    let i = ws.iter().position(|p| p.t >= t).unwrap_or(ws.len() - 1).max(1);
    let (a, b) = (ws[i - 1], ws[i]);
    let span = b.t - a.t;
    if span <= 1e-12 {
        return b.w;
    }
    let u = (t - a.t) / span;
    a.w + (b.w - a.w) * u * u * (3.0 - 2.0 * u)
}

/// The largest multiplier the profile reaches (1 for a plain stroke).
pub fn max_width_mul(s: Option<&PathStroke>) -> f64 {
    if !has_widths(s) {
        return 1.0;
    }
    s.and_then(|s| clean_widths(s.widths.as_deref().unwrap_or_default())).map_or(1.0, |ws| ws.iter().map(|p| p.w).fold(0.0, f64::max))
}

/// Recorded pressure as drawn (`cleanPressure`, happypaint v0.253.0):
/// finite points clamped to 0..1, sorted by `t` (stable), at most
/// [`MAX_WIDTH_POINTS`]. `None` when nothing is left.
pub fn clean_pressure(list: &[PressurePoint]) -> Option<Vec<PressurePoint>> {
    let mut out: Vec<PressurePoint> = list
        .iter()
        .filter(|q| q.t.is_finite() && q.p.is_finite())
        .map(|q| PressurePoint { t: q.t.clamp(0.0, 1.0), p: q.p.clamp(0.0, 1.0) })
        .collect();
    out.sort_by(|a, b| a.t.total_cmp(&b.t));
    out.truncate(MAX_WIDTH_POINTS);
    (!out.is_empty()).then_some(out)
}

/// The pressure at `t` (`pressureAt`): linear between points, held past
/// the ends; 1 with no points.
pub fn pressure_at(ps: &[PressurePoint], t: f64) -> f64 {
    let (Some(first), Some(last)) = (ps.first(), ps.last()) else { return 1.0 };
    if t <= first.t {
        return first.p;
    }
    for w in ps.windows(2) {
        let (a, b) = (w[0], w[1]);
        if t <= b.t {
            let u = if b.t > a.t { (t - a.t) / (b.t - a.t) } else { 1.0 };
            return a.p + (b.p - a.p) * u;
        }
    }
    last.p
}
