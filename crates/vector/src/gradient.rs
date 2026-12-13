//! Gradient fills for shapes (happypaint `engine/vector/gradient.ts`). A
//! gradient lives in its own space, placed by an affine `transform`: linear
//! runs (0,0)→(1,0), radial fills the unit circle. Stops interpolate
//! straight sRGB and opacity, as SVG does; a midpoint bends a segment the
//! way the Gradient tool does.

use onepaint_filters::gradient::{GradStop, sample_stops};
use onepaint_stroke::bezier::{Affine, Gradient, GradientKind, GradientStop, PathFill, PathSpec, Pt};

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

/// The transform for a gradient aimed from `start` to `end`: linear runs
/// between them, radial is centred on `start` and reaches `end`. A
/// similarity, so a radial gradient stays a circle (`aimGradient`).
pub fn aim_gradient(start: Pt, end: Pt) -> Affine {
    let (mut dx, dy) = (end[0] - start[0], end[1] - start[1]);
    if dx.hypot(dy) < 1e-6 {
        dx = 1e-6;
    }
    Affine { a: dx, b: dy, c: -dy, d: dx, e: start[0], f: start[1] }
}

/// The gradient's two on-canvas handles: its start and its end.
pub fn gradient_handles(g: &Gradient) -> (Pt, Pt) {
    let m = &g.transform;
    ([m.e, m.f], [m.a + m.e, m.b + m.f])
}

fn two_stops(from: [f32; 3], to: [f32; 3]) -> Vec<GradientStop> {
    vec![
        GradientStop { offset: 0.0, color: from, opacity: 1.0, ..Default::default() },
        GradientStop { offset: 1.0, color: to, opacity: 1.0, ..Default::default() },
    ]
}

/// A new two-colour gradient over a box `[x, y, w, h]`: linear left to right
/// through the middle, radial from the centre to the farther side.
pub fn default_gradient(kind: GradientKind, b: [f64; 4], from: [f32; 3], to: [f32; 3]) -> Gradient {
    let (cx, cy) = (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0);
    let transform = match kind {
        GradientKind::Linear => aim_gradient([b[0], cy], [b[0] + b[2], cy]),
        GradientKind::Radial => aim_gradient([cx, cy], [cx + b[2].max(b[3]) / 2.0, cy]),
    };
    Gradient { kind, transform, stops: two_stops(from, to), ..Default::default() }
}

/// What a shape is filled with (the Select Shape Fill picker).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillKind {
    None,
    Solid,
    Linear,
    Radial,
}

pub fn fill_kind_of(spec: &PathSpec) -> FillKind {
    match &spec.fill {
        None => FillKind::None,
        Some(PathFill { gradient: None, .. }) => FillKind::Solid,
        Some(PathFill { gradient: Some(g), .. }) => match g.kind {
            GradientKind::Linear => FillKind::Linear,
            GradientKind::Radial => FillKind::Radial,
        },
    }
}

/// The spec with its fill switched to `kind` (`withFillKind`). A new
/// gradient runs `from` → `to` over the shape's box; switching between
/// linear and radial places the new kind afresh and keeps the stops; Solid
/// keeps the colour (or takes `from`); None removes the fill. The fill's
/// opacity is kept; a new fill takes the stroke's.
pub fn with_fill_kind(spec: &PathSpec, kind: FillKind, from: [f32; 3], to: [f32; 3]) -> PathSpec {
    let old = spec.fill.as_ref();
    let opacity = old.map(|f| f.opacity).or(spec.stroke.as_ref().map(|s| s.opacity)).unwrap_or(1.0);
    let gk = match kind {
        FillKind::None => return PathSpec { fill: None, ..spec.clone() },
        FillKind::Solid => {
            let color = old.map_or(from, |f| f.color);
            return PathSpec { fill: Some(PathFill { color, opacity, ..Default::default() }), ..spec.clone() };
        }
        FillKind::Linear => GradientKind::Linear,
        FillKind::Radial => GradientKind::Radial,
    };
    let b = crate::select::geometry_box(std::iter::once(spec)).unwrap_or([0.0, 0.0, 1.0, 1.0]);
    let placed = default_gradient(gk, b, from, to);
    let fill = match old {
        Some(f) if f.gradient.as_ref().is_some_and(|g| g.kind == gk) => return spec.clone(),
        Some(f @ PathFill { gradient: Some(g), .. }) => {
            PathFill { gradient: Some(Gradient { stops: g.stops.clone(), ..placed }), ..f.clone() }
        }
        _ => PathFill { color: from, opacity, gradient: Some(placed), ..Default::default() },
    };
    PathSpec { fill: Some(fill), ..spec.clone() }
}

/// A gradient fill recoloured to two stops `from` → `to`, its aim kept.
pub fn recolor_gradient(spec: &PathSpec, from: [f32; 3], to: [f32; 3]) -> PathSpec {
    let mut out = spec.clone();
    if let Some(f) = out.fill.as_mut()
        && let Some(g) = f.gradient.as_mut()
    {
        f.color = from;
        g.stops = two_stops(from, to);
    }
    out
}

/// The spec with its gradient re-aimed from `start` to `end`.
pub fn aim_spec_gradient(spec: &PathSpec, start: Pt, end: Pt) -> PathSpec {
    let mut out = spec.clone();
    if let Some(g) = out.fill.as_mut().and_then(|f| f.gradient.as_mut()) {
        g.transform = aim_gradient(start, end);
    }
    out
}

/// A drag vector snapped to 45° steps (Shift), its length kept.
pub fn snap_45(v: Pt) -> Pt {
    let l = v[0].hypot(v[1]);
    let step = std::f64::consts::FRAC_PI_4;
    let a = (v[1].atan2(v[0]) / step).round() * step;
    [l * a.cos(), l * a.sin()]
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

    fn rect(x: f64, y: f64, w: f64, h: f64) -> PathSpec {
        use onepaint_stroke::bezier::{PathAnchor, Subpath};
        let pts = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
        PathSpec {
            subpaths: vec![Subpath { anchors: pts.iter().map(|p| PathAnchor::corner(p[0], p[1])).collect(), closed: true }],
            ..Default::default()
        }
    }

    /// The gradient's t at a document point (linear: along the aim).
    fn t_at(g: &Gradient, p: Pt) -> f64 {
        let Some(inv) = invert(&g.transform) else { return f64::NAN };
        let q = inv.apply(p);
        match g.kind {
            GradientKind::Linear => q[0],
            GradientKind::Radial => q[0].hypot(q[1]),
        }
    }

    #[test]
    fn aim_and_handles_round_trip() {
        let g = Gradient { transform: aim_gradient([10.0, 20.0], [40.0, 60.0]), ..Default::default() };
        assert_eq!(gradient_handles(&g), ([10.0, 20.0], [40.0, 60.0]));
        assert!((t_at(&g, [25.0, 40.0]) - 0.5).abs() < 1e-12);
    }

    #[test]
    fn fill_kinds_switch_solid_linear_radial_none() {
        let mut s = rect(0.0, 0.0, 100.0, 100.0);
        s.fill = Some(PathFill { color: [0.0; 3], opacity: 0.8, ..Default::default() });
        let (w, b) = ([1.0f32; 3], [0.0f32; 3]);
        let lin = with_fill_kind(&s, FillKind::Linear, b, w);
        let f = lin.fill.as_ref().map(|f| f.opacity);
        assert_eq!(f, Some(0.8));
        let g = lin.fill.as_ref().and_then(|f| f.gradient.clone()).unwrap_or_default();
        assert_eq!(gradient_handles(&g), ([0.0, 50.0], [100.0, 50.0]));
        assert_eq!(g.stops.len(), 2);
        let rad = with_fill_kind(&lin, FillKind::Radial, w, b);
        let rg = rad.fill.as_ref().and_then(|f| f.gradient.clone()).unwrap_or_default();
        assert_eq!(gradient_handles(&rg).0, [50.0, 50.0]);
        assert_eq!(rg.stops[0].color, b, "the stops are kept");
        assert_eq!(with_fill_kind(&rad, FillKind::Radial, w, b), rad);
        let solid = with_fill_kind(&rad, FillKind::Solid, w, b);
        assert_eq!(solid.fill, Some(PathFill { color: b, opacity: 0.8, ..Default::default() }));
        assert!(with_fill_kind(&solid, FillKind::None, w, b).fill.is_none());
        assert_eq!(fill_kind_of(&rad), FillKind::Radial);
    }

    #[test]
    fn recolour_and_re_aim_keep_the_rest() {
        let mut s = rect(0.0, 0.0, 100.0, 100.0);
        s = with_fill_kind(&s, FillKind::Linear, [0.0; 3], [1.0; 3]);
        let r = recolor_gradient(&s, [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let g = r.fill.as_ref().and_then(|f| f.gradient.clone()).unwrap_or_default();
        assert_eq!(g.stops[0].color, [1.0, 0.0, 0.0]);
        assert_eq!(gradient_handles(&g), ([0.0, 50.0], [100.0, 50.0]));
        let a = aim_spec_gradient(&r, [50.0, 0.0], [50.0, 100.0]);
        let g = a.fill.as_ref().and_then(|f| f.gradient.clone()).unwrap_or_default();
        assert!((t_at(&g, [10.0, 25.0]) - 0.25).abs() < 1e-12);
    }

    #[test]
    fn snapping_keeps_the_length() {
        let v = snap_45([10.0, 1.0]);
        assert!((v[0] - 101f64.sqrt()).abs() < 1e-9 && v[1].abs() < 1e-9);
    }
}
