//! Gradient fills for shapes (happypaint `engine/vector/gradient.ts`). A
//! gradient lives in its own space, placed by an affine `transform`: linear
//! runs (0,0)→(1,0), radial fills the unit circle. Stops interpolate
//! straight sRGB and opacity, as SVG does; a midpoint bends a segment the
//! way the Gradient tool does.

use onepaint_filters::gradient::{GradStop, sample_stops};
use onepaint_stroke::bezier::{Affine, Gradient, GradientStop};

/// Stops as SVG and Canvas expect them: offsets clamped to 0..1 and never
/// decreasing, opacity clamped, at least one stop; a midpoint of ½ is no
/// midpoint (`normalizeStops`).
pub fn normalize_stops(stops: &[GradientStop]) -> Vec<GradientStop> {
    let mut prev = 0.0f64;
    let out: Vec<GradientStop> = stops
        .iter()
        .map(|s| {
            let o = if s.offset.is_finite() { s.offset } else { 0.0 };
            let offset = prev.max(o.clamp(0.0, 1.0));
            prev = offset;
            let mid = s.mid.filter(|m| (m - 0.5).abs() > 1e-6);
            GradientStop { offset, color: s.color, opacity: s.opacity.clamp(0.0, 1.0), mid, ..Default::default() }
        })
        .collect();
    if out.is_empty() { vec![GradientStop { opacity: 1.0, ..Default::default() }] } else { out }
}

fn resolved(stops: &[GradientStop]) -> Vec<GradStop> {
    stops.iter().map(|s| GradStop { pos: s.offset, color: s.color.map(f64::from), opacity: f64::from(s.opacity), mid: s.mid }).collect()
}

/// Straight RGBA at `t` (clamped to 0..1).
pub fn sample(stops: &[GradientStop], t: f64) -> [f64; 4] {
    let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 };
    sample_stops(&resolved(&normalize_stops(stops)), t)
}

/// Stops for a renderer that only interpolates linearly: a segment with a
/// midpoint gets 7 extra stops along its bent curve (`linearStops`).
pub fn linear_stops(stops: &[GradientStop]) -> Vec<GradientStop> {
    const SAMPLES: usize = 8;
    let norm = normalize_stops(stops);
    if norm.iter().all(|s| s.mid.is_none()) {
        return norm;
    }
    let res = resolved(&norm);
    let mut out = Vec::new();
    for (i, s) in norm.iter().enumerate() {
        out.push(GradientStop { mid: None, ..s.clone() });
        let Some(next) = norm.get(i + 1) else { continue };
        if s.mid.is_none() || next.offset - s.offset < 1e-6 {
            continue;
        }
        for k in 1..SAMPLES {
            let t = s.offset + (next.offset - s.offset) * k as f64 / SAMPLES as f64;
            let c = sample_stops(&res, t);
            out.push(GradientStop {
                offset: t,
                color: [c[0] as f32, c[1] as f32, c[2] as f32],
                opacity: c[3] as f32,
                ..Default::default()
            });
        }
    }
    out
}

/// The inverse of `m`, or `None` when it squashes the plane flat.
pub fn invert(m: &Affine) -> Option<Affine> {
    let det = m.a * m.d - m.b * m.c;
    if !det.is_finite() || det.abs() < 1e-12 {
        return None;
    }
    Some(Affine {
        a: m.d / det,
        b: -m.b / det,
        c: -m.c / det,
        d: m.a / det,
        e: (m.c * m.f - m.d * m.e) / det,
        f: (m.b * m.e - m.a * m.f) / det,
    })
}

/// The first stop's colour: what a gradient squashed flat shows.
pub fn first_colour(g: &Gradient) -> [f64; 4] {
    sample(&g.stops, 0.0)
}

#[cfg(test)]
mod tests {
    //! Ported from `gradient.test.ts`.
    use super::*;

    fn stop(offset: f64, v: f32, mid: Option<f64>) -> GradientStop {
        GradientStop { offset, color: [v, v, v], opacity: 1.0, mid, ..Default::default() }
    }

    #[test]
    fn stops_are_clamped_and_never_go_back() {
        let n = normalize_stops(&[stop(0.5, 0.0, None), stop(0.2, 1.0, Some(0.5)), stop(1.5, 1.0, Some(0.3))]);
        assert_eq!(n.iter().map(|s| s.offset).collect::<Vec<_>>(), [0.5, 0.5, 1.0]);
        assert_eq!(n[1].mid, None, "a ½ midpoint is no midpoint");
        assert_eq!(n[2].mid, Some(0.3));
        assert_eq!(normalize_stops(&[]).len(), 1);
    }

    #[test]
    fn midpoints_become_extra_stops_on_the_bent_curve() {
        let s = [stop(0.0, 0.0, Some(0.25)), stop(1.0, 1.0, None)];
        let l = linear_stops(&s);
        assert_eq!(l.len(), 9);
        assert!(l.iter().all(|s| s.mid.is_none()));
        // At the midpoint the colour is halfway.
        let at = |t: f64| sample(&s, t)[0];
        assert!((at(0.25) - 0.5).abs() < 1e-9);
        assert!((f64::from(l[2].color[0]) - at(0.25)).abs() < 1e-6, "{:?}", l[2]);
        // No midpoints: unchanged.
        assert_eq!(linear_stops(&[stop(0.0, 0.0, None), stop(1.0, 1.0, None)]).len(), 2);
    }

    #[test]
    fn invert_round_trips() {
        let m = Affine { a: 2.0, b: 1.0, c: -1.0, d: 3.0, e: 5.0, f: -4.0 };
        let i = invert(&m).unwrap();
        let p = m.apply([7.0, 2.0]);
        let q = i.apply(p);
        assert!((q[0] - 7.0).abs() < 1e-9 && (q[1] - 2.0).abs() < 1e-9);
        assert!(invert(&Affine { a: 1.0, b: 2.0, c: 2.0, d: 4.0, e: 0.0, f: 0.0 }).is_none());
    }
}
