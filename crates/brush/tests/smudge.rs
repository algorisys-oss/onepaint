#![allow(clippy::unwrap_used)]
use onepaint_brush::smudge::{Smudge, SmudgeParams, WetParams};
use onepaint_brush::symmetry::{Symmetry, SymmetryMode};
use onepaint_brush::{Tip, presets};
use onepaint_raster::{Rect, Surface};
use onepaint_stroke::StrokePoint;

fn pt(x: f64, y: f64) -> StrokePoint {
    StrokePoint { x, y, pressure: 1.0, tilt_x: 0.0, tilt_y: 0.0, twist: 0.0, t: None }
}

fn params(strength: f64, wet: Option<WetParams>) -> SmudgeParams {
    SmudgeParams {
        size: 20.0,
        strength,
        hardness: 0.35,
        tip: Tip::Circle,
        size_pressure: 0.0,
        flow_pressure: 0.0,
        spacing: None,
        wet,
        impasto: 0.0,
        blend: 0.0,
    }
}

const DOC: Rect = Rect { x: 0, y: 0, w: 200, h: 100 };

fn red_square() -> Surface {
    let mut s = Surface::new();
    let r = Rect::new(10, 30, 40, 40);
    s.write_rect(r, &[1.0, 0.0, 0.0, 1.0].repeat((r.w * r.h) as usize));
    s
}

fn drag(sm: &mut Smudge, s: &mut Surface, x0: f64, x1: f64, y: f64) {
    let mut x = x0;
    while x <= x1 {
        sm.add(s, pt(x, y), None);
        x += 2.0;
    }
}

#[test]
fn symmetry_transforms_follow_the_table() {
    let sym = |mode| Symmetry { mode, ..Default::default() };
    assert_eq!(sym(SymmetryMode::Off).transforms(100, 100).len(), 1);
    let v = sym(SymmetryMode::Vertical).transforms(100, 80);
    let (x, y) = v[1].apply(10.0, 20.0);
    assert!((x - 90.0).abs() < 1e-9 && (y - 20.0).abs() < 1e-9, "vertical mirrors x: {x},{y}");
    let h = sym(SymmetryMode::Horizontal).transforms(100, 80);
    let (x, y) = h[1].apply(10.0, 20.0);
    assert!((x - 10.0).abs() < 1e-9 && (y - 60.0).abs() < 1e-9);
    assert_eq!(sym(SymmetryMode::Both).transforms(100, 80).len(), 4);
    let r = Symmetry { mode: SymmetryMode::Radial, radial_count: 4, ..Default::default() }.transforms(100, 100);
    assert_eq!(r.len(), 4);
    let (x, y) = r[1].apply(60.0, 50.0);
    assert!((x - 50.0).abs() < 1e-9 && (y - 60.0).abs() < 1e-9, "90° rotation: {x},{y}");
    let r = Symmetry { mode: SymmetryMode::Radial, radial_count: 99, ..Default::default() }.transforms(10, 10);
    assert_eq!(r.len(), 24);
}

#[test]
fn mirrored_brush_stroke_is_pixel_symmetric() {
    let b = presets().into_iter().find(|b| b.tip_id == "round" || b.id.contains("round")).unwrap();
    let mut b = b;
    b.size = 10.0;
    b.taper = None;
    let mut e = onepaint_brush::StrokeEngine::new(b, [0.0, 0.0, 1.0], 7);
    e.set_symmetry(Symmetry { mode: SymmetryMode::Vertical, ..Default::default() }.transforms(100, 60));
    let mut dabs = e.begin(pt(10.0, 30.0));
    for i in 1..20 {
        dabs.extend(e.add(pt(10.0 + i as f64, 30.0 + i as f64 * 0.5)));
    }
    dabs.extend(e.end());
    let mut s = Surface::new();
    for d in &dabs {
        onepaint_brush::rasterize_dab(&mut s, d, false, None);
    }
    let mut ink = 0.0;
    for y in 0..60 {
        for x in 0..50 {
            let (a, b) = (s.get(x, y)[3], s.get(99 - x, y)[3]);
            assert!((a - b).abs() < 1e-3, "({x},{y}) {a} vs {b}");
            ink += a;
        }
    }
    assert!(ink > 10.0);
}

#[test]
fn smudge_drags_red_into_white() {
    let mut s = red_square();
    let mut sm = Smudge::new(params(0.6, None), None, None, Vec::new(), DOC, false, pt(40.0, 50.0));
    drag(&mut sm, &mut s, 40.0, 80.0, 50.0);
    let px = s.get(60, 50);
    assert!(px[3] > 0.05 && px[0] > 0.05, "red carried out: {px:?}");
    assert!(px[1].abs() < 1e-4, "only red is carried");
}

#[test]
fn zero_strength_changes_nothing() {
    let mut s = red_square();
    let before = s.read_rect(DOC);
    let mut sm = Smudge::new(params(0.0, None), None, None, Vec::new(), DOC, false, pt(40.0, 50.0));
    drag(&mut sm, &mut s, 40.0, 80.0, 50.0);
    assert_eq!(s.read_rect(DOC), before);
}

#[test]
fn alpha_lock_adds_no_coverage_outside() {
    let mut s = red_square();
    let mut sm = Smudge::new(params(0.9, None), None, None, Vec::new(), DOC, true, pt(40.0, 50.0));
    drag(&mut sm, &mut s, 40.0, 80.0, 50.0);
    assert_eq!(s.get(60, 50)[3], 0.0);
    assert!((s.get(45, 50)[3] - 1.0).abs() < 1e-3);
}

#[test]
fn mixer_paints_its_reservoir_on_transparent() {
    let wet = WetParams { mix: 0.0, load: 1.0, wetness: 0.5, pigment: false, dab_spacing: None };
    let mut s = Surface::new();
    let mut sm = Smudge::new(params(0.9, Some(wet)), Some([0.0, 1.0, 0.0]), None, Vec::new(), DOC, false, pt(20.0, 50.0));
    drag(&mut sm, &mut s, 20.0, 60.0, 50.0);
    let px = s.get(40, 50);
    assert!(px[3] > 0.5 && px[1] > 0.5 && px[0] < 1e-3, "{px:?}");
}

#[test]
fn mixer_runs_out_of_paint() {
    let wet = WetParams { mix: 0.3, load: 0.05, wetness: 0.0, pigment: false, dab_spacing: None };
    let mut s = Surface::new();
    let mut sm = Smudge::new(params(0.9, Some(wet)), Some([1.0, 0.0, 0.0]), None, Vec::new(), DOC, false, pt(10.0, 50.0));
    drag(&mut sm, &mut s, 10.0, 190.0, 50.0);
    assert!(s.get(20, 50)[3] > s.get(180, 50)[3] + 0.2, "head {} tail {}", s.get(20, 50)[3], s.get(180, 50)[3]);
}

#[test]
fn pigment_mixer_turns_yellow_on_blue_green() {
    let wet = WetParams { mix: 0.5, load: 1.0, wetness: 1.0, pigment: true, dab_spacing: None };
    let mut s = Surface::new();
    let r = Rect::new(0, 0, 200, 100);
    s.write_rect(r, &[0.0, 0.0, 1.0, 1.0].repeat((r.w * r.h) as usize));
    let mut sm = Smudge::new(params(0.98, Some(wet)), Some([1.0, 1.0, 0.0]), None, Vec::new(), DOC, false, pt(20.0, 50.0));
    drag(&mut sm, &mut s, 20.0, 100.0, 50.0);
    let px = s.get(60, 50);
    assert!(px[1] > px[0] && px[1] > px[2] * 0.8, "greenish: {px:?}");
}

#[test]
fn radial_smudge_smears_every_copy() {
    let mut s = Surface::new();
    let r = Rect::new(0, 0, 200, 100);
    s.write_rect(r, &[1.0, 1.0, 1.0, 1.0].repeat((r.w * r.h) as usize));
    let tf = Symmetry { mode: SymmetryMode::Radial, radial_count: 2, ..Default::default() }.transforms(200, 100);
    let wet = WetParams { mix: 0.0, load: 1.0, wetness: 0.0, pigment: false, dab_spacing: None };
    let mut sm = Smudge::new(params(0.9, Some(wet)), Some([0.0, 0.0, 0.0]), None, tf, DOC, false, pt(20.0, 50.0));
    drag(&mut sm, &mut s, 20.0, 50.0, 50.0);
    assert!(s.get(35, 50)[0] < 0.5 && s.get(164, 49)[0] < 0.5, "both copies darkened");
}

#[test]
fn a_loaded_patch_paints_its_layout() {
    // A patch red over the left half, blue over the right, down a vertical stroke.
    let mut src = Vec::new();
    for _ in 0..40 {
        for x in 0..40 {
            src.extend(if x < 20 { [1.0, 0.0, 0.0, 1.0] } else { [0.0, 0.0, 1.0, 1.0] });
        }
    }
    let patch = onepaint_brush::smudge::Reservoir::from_canvas(&src, Rect::new(0, 0, 40, 40), 20.0, 20.0, 20.0).unwrap();
    let wet = WetParams { mix: 0.0, load: 1.0, wetness: 0.0, pigment: true, dab_spacing: None };
    let mut s = Surface::new();
    let mut sm = Smudge::new(params(0.9, Some(wet)), Some([0.0, 1.0, 0.0]), Some(patch), Vec::new(), DOC, false, pt(105.0, 30.0));
    for y in 0..20 {
        sm.add(&mut s, pt(105.0, 30.0 + 2.0 * y as f64), None);
    }
    let (l, r) = (s.get(100, 50), s.get(110, 50));
    assert!(l[3] > 0.5 && l[0] > 0.9 * l[3] && l[2] < 0.05, "left of the dab is red: {l:?}");
    assert!(r[3] > 0.5 && r[2] > 0.9 * r[3] && r[0] < 0.05, "right is blue: {r:?}");
    assert!(l[1] < 1e-3 && r[1] < 1e-3, "the flat colour isn't used");

    // A patch half over transparency: the empty half only smears.
    let mut half = Vec::new();
    for _ in 0..40 {
        for x in 0..40 {
            half.extend(if x < 20 { [1.0, 0.0, 0.0, 1.0] } else { [0.0; 4] });
        }
    }
    let patch = onepaint_brush::smudge::Reservoir::from_canvas(&half, Rect::new(0, 0, 40, 40), 20.0, 20.0, 20.0).unwrap();
    let mut s = Surface::new();
    let mut sm = Smudge::new(params(0.9, Some(wet)), Some([0.0, 1.0, 0.0]), Some(patch), Vec::new(), DOC, false, pt(105.0, 30.0));
    for y in 0..20 {
        sm.add(&mut s, pt(105.0, 30.0 + 2.0 * y as f64), None);
    }
    assert!(s.get(100, 50)[3] > 0.5);
    assert!(s.get(110, 50)[3] < 1e-3, "no paint where the patch is empty: {:?}", s.get(110, 50));
}

// ── happypaint v0.256.3 and v0.256.5 ──

/// Alpha along the middle of a wet stroke, and the whole stroke's alpha.
fn wet_line(dab_spacing: Option<f64>) -> (Vec<f32>, f32) {
    let wet = WetParams { mix: 0.65, load: 1.0, wetness: 0.75, pigment: false, dab_spacing };
    let mut p = params(0.7, Some(wet));
    p.size = 40.0;
    let mut s = Surface::new();
    let mut sm = Smudge::new(p, Some([0.0, 0.0, 1.0]), None, Vec::new(), DOC, false, pt(30.0, 50.0));
    drag(&mut sm, &mut s, 30.0, 170.0, 50.0);
    let a = |r: Rect| s.read_rect(r).chunks(4).map(|p| p[3]).collect::<Vec<_>>();
    (a(Rect::new(60, 36, 60, 1)), a(DOC).iter().sum())
}

#[test]
fn dense_watercolour_dabs_leave_no_beads_and_paint_as_much() {
    let ripple = |v: &[f32]| v.iter().cloned().fold(f32::MIN, f32::max) - v.iter().cloned().fold(f32::MAX, f32::min);
    let ((classic, ca), (dense, da)) = (wet_line(None), wet_line(Some(0.1)));
    assert!(ripple(&dense) < ripple(&classic) * 0.5, "{} vs {}", ripple(&dense), ripple(&classic));
    assert!((da / ca - 1.0).abs() < 0.15, "same paint per distance: {da} vs {ca}");
    for id in ["watercolor", "wet-wash", "watercolor-wet"] {
        assert_eq!(onepaint_brush::preset(id).unwrap().wet().unwrap().dab_spacing, Some(0.1), "{id}");
    }
    assert_eq!(onepaint_brush::preset("gouache").and_then(|b| b.wet()).and_then(|w| w.dab_spacing), None);
}

#[test]
fn a_wet_brush_without_body_levels_the_relief_it_covers() {
    let levels = |mix: f64, impasto: f64| {
        let wet = WetParams { mix, load: 1.0, wetness: 0.5, pigment: false, dab_spacing: None };
        let p = SmudgeParams { impasto, ..params(1.0, Some(wet)) };
        let mut sm = Smudge::new(p, Some([1.0, 0.0, 0.0]), None, Vec::new(), DOC, false, pt(30.0, 50.0));
        drag(&mut sm, &mut Surface::new(), 30.0, 60.0, 50.0);
        let flatten = sm.blend_flatten();
        let (build, level) = sm.take_height();
        (build.len(), level.first().map(|d| d.amount), flatten)
    };
    assert_eq!(levels(0.0, 0.0), (0, Some(1.0), 1.0), "opaque paint levels it fully");
    let (_, glaze, _) = levels(0.75, 0.0);
    assert!((glaze.unwrap() - 0.25).abs() < 1e-9, "a glaze keeps most of it");
    let (built, level, _) = levels(0.0, 0.5);
    assert!(built > 0 && level.is_none(), "body paint builds instead");
}
