//! Ported from happypaint `brush/dip-ink.test.ts` (v0.256.0).
#![allow(clippy::unwrap_used)]
use onepaint_brush::dip_ink::*;
use onepaint_brush::{Dab, StrokeEngine, preset};
use onepaint_stroke::{Mulberry32, StrokePoint};

const NEVER: f64 = 1.0; // streak noise that never breaks the line
const ALWAYS: f64 = 0.0;

#[test]
fn a_loaded_nib_draws_in_full_and_a_low_one_pales_then_scratches() {
    assert_eq!(ink_factors(1.0, ALWAYS), (1.0, 1.0));
    assert_eq!(ink_factors(INK_PALE_FROM, ALWAYS), (1.0, 1.0));
    assert_eq!(ink_factors(f64::NAN, ALWAYS), (1.0, 1.0), "bad levels count as full");
    let f = |l| ink_factors(l, NEVER).0;
    assert!(f(0.3) < 1.0 && f(0.2) < f(0.3) && f(INK_DRY_FROM) < f(0.2));
    // It never stops.
    assert!(f(0.0) >= INK_FLOOR * 0.99 && ink_factors(0.0, ALWAYS).0 > 0.0);
    assert!(ink_factors(0.0, ALWAYS).1 >= 0.65 - 1e-9);
    // The line breaks up only once dry.
    assert_eq!(ink_factors(INK_DRY_FROM + 0.01, ALWAYS).1, 1.0);
    assert!(ink_factors(0.02, ALWAYS).0 < ink_factors(0.02, NEVER).0);
}

#[test]
fn the_dry_streak_is_smooth_and_reproducible() {
    let (mut r1, mut r2) = (Mulberry32::new(7), Mulberry32::new(7));
    let (mut a, mut b) = (DryStreak::new(&mut r1), DryStreak::new(&mut r2));
    let mut prev = a.at(0.0, &mut r1);
    assert_eq!(prev, b.at(0.0, &mut r2));
    for i in 1..400 {
        let d = f64::from(i) * 0.5;
        let v = a.at(d, &mut r1);
        assert!((0.0..=1.0).contains(&v) && (v - prev).abs() < 0.3, "{d}: {prev} → {v}");
        assert_eq!(b.at(d, &mut r2), v);
        prev = v;
    }
}

#[test]
fn ink_use_follows_width_and_distance() {
    assert!((ink_use(INK_STROKE_PX, 5.0, 10.0, PER_DIP_DEFAULT) - 1.0 / PER_DIP_DEFAULT).abs() < 1e-6);
    assert!(ink_use(100.0, 5.0, 10.0, 2.5) > ink_use(100.0, 1.0, 10.0, 2.5) * 3.0);
    assert!(ink_use(100.0, 0.01, 10.0, 2.5) > 0.0);
    assert_eq!(ink_use(0.0, 5.0, 10.0, 2.5), 0.0);
    assert_eq!([0.0, 99.0, f64::NAN].map(coerce_per_dip), [1.0, 20.0, PER_DIP_DEFAULT]);
}

#[test]
fn only_ink_nibs_take_it_and_no_preset_carries_it() {
    assert!(is_ink_brush("crowquill") && is_ink_brush("manga-g-pen"));
    assert!(!is_ink_brush("manga-millipen") && !is_ink_brush("pencil") && !is_ink_brush("no-such-brush"));
    assert!(onepaint_brush::presets().iter().all(|p| !p.extra.contains_key("dipInk")));
}

fn line(ink: Option<DipInk>) -> (Vec<Dab>, Option<f64>) {
    let mut b = preset("crowquill").unwrap();
    (b.smoothing, b.stabilizer, b.taper, b.size) = (0.0, None, None, 10.0);
    let mut e = StrokeEngine::new(b, [0.0; 3], 3);
    e.set_dip_ink(ink);
    let mut out = e.begin(StrokePoint::at(0.0, 0.0, 1.0, 0.0));
    for i in 1..=300 {
        out.extend(e.add(StrokePoint::at(f64::from(i) * 10.0, 0.0, 1.0, f64::from(i) * 8.0)));
    }
    out.extend(e.end());
    (out, e.ink_left())
}

#[test]
fn a_long_stroke_runs_dry_and_a_full_nib_changes_nothing_at_first() {
    let (plain, none) = line(None);
    let (dipped, left) = line(Some(DipInk { per_dip: 1.0, level: 1.0 }));
    assert_eq!(none, None);
    assert_eq!(left, Some(0.0));
    assert_eq!(plain.len(), dipped.len());
    assert_eq!(plain[..5], dipped[..5]);
    let (p, d) = (plain.last().unwrap(), dipped.last().unwrap());
    assert!(d.alpha < p.alpha && d.radius < p.radius && d.alpha > 0.0);
    assert_eq!(line(Some(DipInk { per_dip: 1.0, level: 1.0 })).0, dipped, "a replay scratches the same way");
}
