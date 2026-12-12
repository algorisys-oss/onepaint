#![allow(clippy::unwrap_used)]
//! The live wet simulation (spec 35 B).
use onepaint_brush::fluid::*;
use onepaint_raster::{Rect, Surface};

const DOC: Rect = Rect::new(0, 0, 400, 300);

fn dab(x: f64, y: f64, water: f64, pigment: f64, color: [f32; 3]) -> WetDab {
    WetDab { x, y, radius: 20.0, water, pigment, color, vx: 0.0, vy: 0.0, rewet: 0.0, dry: 0.0, grain_thr: 0.0, halo: 1.0, rot: 0.0 }
}

fn stroke(sim: &mut FluidSim, y: f64, water: f64, pigment: f64, color: [f32; 3]) {
    let dabs: Vec<_> = (0..40).map(|i| dab(150.0 + i as f64 * 2.5, y, water, pigment, color)).collect();
    sim.deposit(&dabs, None, None);
}

fn layer_mass(l: &Surface) -> f64 {
    l.read_rect(DOC).as_chunks::<4>().0.iter().map(|p| p[3] as f64).sum()
}

fn steps(sim: &mut FluidSim, layer: &mut Surface, n: usize) {
    for _ in 0..n {
        sim.step(layer, sim.rect(), false);
    }
}

#[test]
fn a_step_moves_exactly_what_settles_into_the_layer() {
    // Damp enough to bloom, too shallow for the slope force to set it flowing
    // (semi-Lagrangian flow isn't conservative: spreading puddles gain mass,
    // as in happypaint). Onto an empty layer, source-over adds alpha exactly.
    let mut sim = FluidSim::new(DOC, Rect::new(140, 130, 140, 40), false);
    stroke(&mut sim, 150.0, 0.09, 0.4, [0.1, 0.2, 0.8]);
    let total = sim.suspended_mass();
    assert!(total > 100.0);
    let mut layer = Surface::new();
    steps(&mut sim, &mut layer, 1);
    let settled = layer_mass(&layer);
    assert!(settled > 1.0, "some has settled");
    let now = sim.suspended_mass() + settled;
    assert!((now - total).abs() / total < 0.005, "deposited {total}, now {now}");
}

#[test]
fn water_blooms_and_evaporates_and_dry_now_settles_everything() {
    let mut sim = FluidSim::new(DOC, Rect::new(140, 130, 140, 40), false);
    stroke(&mut sim, 150.0, 2.0, 0.4, [0.8, 0.1, 0.1]);
    let w0 = sim.peak_water();
    let mut layer = Surface::new();
    let reach = |s: &FluidSim| {
        let mut l = Surface::new();
        s.preview().tiles().for_each(|((tx, ty), t)| l.set_tile(tx, ty, Some(t.clone())));
        (150..300).rev().find(|&y| l.get(200, y)[3] > 0.01).unwrap_or(0)
    };
    let before = reach(&sim);
    steps(&mut sim, &mut layer, 120);
    assert!(reach(&sim) > before + 3, "the wash blooms outward: {before} → {}", reach(&sim));
    assert!(sim.peak_water() < w0, "evaporates");
    let total = sim.suspended_mass() + layer_mass(&layer);
    sim.dry_now(&mut layer, sim.rect());
    assert_eq!(sim.suspended_mass(), 0.0);
    assert!(layer_mass(&layer) >= total * 0.97, "force-dry settles it all");
}

#[test]
fn oils_stay_put_and_never_dry_on_their_own() {
    let mut sim = FluidSim::new(DOC, Rect::new(140, 130, 140, 40), true);
    stroke(&mut sim, 150.0, 2.0, 0.5, [0.9, 0.7, 0.1]);
    let (w0, m0) = (sim.water(), sim.suspended_mass());
    let mut layer = Surface::new();
    steps(&mut sim, &mut layer, 60);
    assert!((sim.water() - w0).abs() / w0 < 0.05, "no evaporation");
    assert_eq!(layer_mass(&layer), 0.0, "nothing bakes while wet");
    assert!((sim.suspended_mass() - m0).abs() / m0 < 0.01);
}

#[test]
fn tilt_runs_wet_paint_downhill() {
    let centroid = |tilt: f32| {
        let mut sim = FluidSim::new(DOC, Rect::new(140, 100, 140, 100), false);
        sim.set_tilt(0.0, tilt);
        stroke(&mut sim, 120.0, 2.5, 0.4, [0.1, 0.5, 0.2]);
        let mut layer = Surface::new();
        steps(&mut sim, &mut layer, 80);
        sim.dry_now(&mut layer, sim.rect());
        let px = layer.read_rect(DOC);
        let (mut m, mut my) = (0.0, 0.0);
        for (i, p) in px.as_chunks::<4>().0.iter().enumerate() {
            m += p[3] as f64;
            my += p[3] as f64 * (i / DOC.w as usize) as f64;
        }
        my / m
    };
    let (flat, down) = (centroid(0.0), centroid(1.0));
    assert!(down > flat + 1.0, "flat {flat}, tilted {down}");
}

#[test]
fn rewet_lifts_dried_paint_back_into_suspension() {
    let mut layer = Surface::new();
    for y in 100..200 {
        for x in 100..300 {
            layer.set(x, y, [0.5, 0.0, 0.0, 0.5]);
        }
    }
    let before = layer_mass(&layer);
    let mut sim = FluidSim::new(DOC, Rect::new(140, 130, 140, 40), false);
    // One dab moves mass exactly (overlapping dabs all lift from the
    // pre-batch layer, as in happypaint).
    let dabs = [WetDab { rewet: 0.9 * 0.8 * 0.08, ..dab(200.0, 150.0, 2.4, 0.0, [0.0; 3]) }];
    sim.deposit(&dabs, None, Some(&mut layer));
    let lifted = before - layer_mass(&layer);
    assert!(lifted > 1.0, "paint left the layer");
    assert!((sim.suspended_mass() - lifted).abs() < lifted * 0.01, "and went into suspension");
}

#[test]
fn wet_into_wet_mixes_through_pigment() {
    // Yellow into wet blue: KM makes green, not grey.
    let mut sim = FluidSim::new(DOC, Rect::new(140, 130, 140, 40), false);
    stroke(&mut sim, 150.0, 2.0, 0.4, [0.0, 0.05, 0.8]);
    stroke(&mut sim, 150.0, 2.0, 0.4, [0.9, 0.8, 0.0]);
    let mut layer = Surface::new();
    sim.dry_now(&mut layer, sim.rect());
    let p = layer.get(200, 150);
    let (r, g, b) = (p[0] / p[3], p[1] / p[3], p[2] / p[3]);
    assert!(g > r && g > b, "green: {r} {g} {b}");
}

#[test]
fn the_simulation_is_deterministic_and_drags_with_the_brush() {
    let run = || {
        let mut sim = FluidSim::new(DOC, Rect::new(140, 130, 140, 40), false);
        stroke(&mut sim, 150.0, 2.0, 0.4, [0.3, 0.3, 0.9]);
        let push: Vec<_> = (0..20).map(|i| WetDab { vx: 8.0, ..dab(160.0 + i as f64 * 4.0, 150.0, 0.0, 0.0, [0.0; 3]) }).collect();
        sim.deposit(&push, None, None);
        let mut layer = Surface::new();
        steps(&mut sim, &mut layer, 30);
        (layer.read_rect(DOC), sim.preview().read_rect(sim.rect()))
    };
    assert!(run() == run());
}

/// Spec 58 (happypaint v0.199.2): a halo wets the paper out to
/// `radius · halo`; the pigment stays within the radius.
#[test]
fn a_halo_wets_past_the_pigment() {
    let mut sim = FluidSim::new(DOC, Rect::new(150, 120, 100, 60), false);
    sim.deposit(&[WetDab { halo: 1.5, ..dab(200.0, 150.0, 2.0, 0.6, [0.1, 0.2, 0.8]) }], None, None);
    // 25 px out: past the 20 px radius, inside the 30 px halo.
    let (w, a) = sim.at(225, 150);
    assert!(w > 0.5 && a == 0.0, "water {w}, pigment {a}");
    let (w, _) = sim.at(233, 150);
    assert_eq!(w, 0.0);
    // No halo: no water past the radius.
    let mut plain = FluidSim::new(DOC, Rect::new(150, 120, 100, 60), false);
    plain.deposit(&[dab(200.0, 150.0, 2.0, 0.6, [0.1, 0.2, 0.8])], None, None);
    assert_eq!(plain.at(225, 150).0, 0.0);
    // The preset's field: absent = 1, clamped to 1..3.
    let f: Fluid = serde_json::from_str(r#"{"water":1.6,"pigment":0.65}"#).unwrap();
    assert_eq!(f.halo(), 1.0);
    assert_eq!(Fluid { halo: 9.0, ..f }.halo(), 3.0);
    assert_eq!(onepaint_brush::preset("watercolor-live-wet").unwrap().fluid().unwrap().halo(), 1.5);
}

/// Spec 58 (happypaint v0.199.1, paper absorbs): water only moves between
/// wet pixels, so a damp patch doesn't creep into the dry paper around it,
/// and a soaking one spreads into it only slowly.
#[test]
fn damp_paint_stays_put_and_soaking_paint_spreads() {
    // Water 3 px past the dab's 20 px radius after a second.
    let past_edge = |water: f64| {
        let mut sim = FluidSim::new(DOC, Rect::new(150, 120, 100, 60), false);
        sim.deposit(&[dab(200.0, 150.0, water, 0.5, [0.1, 0.2, 0.8])], None, None);
        let mut layer = Surface::new();
        steps(&mut sim, &mut layer, 60);
        sim.at(223, 150).0
    };
    let (damp, soaking) = (past_edge(0.2), past_edge(2.0));
    assert!(damp < 1e-3, "a damp patch stays inside its dab: {damp}");
    // Dry paper drinks the front: before v0.199 this reached ~1.5.
    assert!(soaking > 0.05 && soaking < 0.5, "a soaking one spreads, slowly: {soaking}");
}

/// Spec 58 B (happypaint v0.195.3): live dabs take the brush tip. A
/// squashed tip lays a squashed dab, turned by the dab's rotation; an image
/// tip lays its own shape.
#[test]
fn live_dabs_take_the_tip() {
    let wet = |tip: Option<&WetTip>, rot: f64, x: i32, y: i32| {
        let mut sim = FluidSim::new(DOC, Rect::new(150, 120, 100, 60), false);
        sim.deposit(&[WetDab { rot, ..dab(200.0, 150.0, 2.0, 0.6, [0.1, 0.2, 0.8]) }], tip, None);
        sim.at(x, y)
    };
    let flat = WetTip { mask: None, roundness: 0.3 };
    // 12 px off-centre: inside the round dab, outside the squashed one (6 px half-height)…
    assert!(wet(None, 0.0, 200, 162).0 > 0.5);
    assert_eq!(wet(Some(&flat), 0.0, 200, 162), (0.0, 0.0));
    assert!(wet(Some(&flat), 0.0, 212, 150).1 > 0.0, "still long across");
    // …and turned a quarter, the other way round.
    assert!(wet(Some(&flat), std::f64::consts::FRAC_PI_2, 200, 162).1 > 0.0);
    assert_eq!(wet(Some(&flat), std::f64::consts::FRAC_PI_2, 212, 150), (0.0, 0.0));
    // An image tip: nothing outside its square, its own coverage inside.
    let mask = std::sync::Arc::new(onepaint_brush::TipMask { size: 2, data: vec![1.0, 1.0, 0.0, 0.0] });
    let half = WetTip { mask: Some(mask), roundness: 1.0 };
    assert!(wet(Some(&half), 0.0, 200, 140).0 > 1.0, "top half wet");
    assert_eq!(wet(Some(&half), 0.0, 200, 160).0, 0.0, "bottom half dry");
}

/// Which brushes shape their live dabs (`resolveWetTip`): image tips and
/// squashed tips; a plain round tip keeps the disc.
#[test]
fn the_tip_a_live_brush_paints_with() {
    let mut b = onepaint_brush::preset("watercolor-live-wet").unwrap();
    b.tip_id = "round".into();
    b.tip_roundness = None;
    assert!(WetTip::of(&b).is_none());
    b.tip_roundness = Some(0.4);
    b.tip_angle_deg = Some(30.0);
    let (tip, form) = WetTip::of(&b).unwrap();
    assert!(tip.mask.is_none() && tip.roundness == 0.4);
    assert!((form.angle + 30f64.to_radians()).abs() < 1e-12, "degrees counter-clockwise, y down");
    b.tip_roundness = Some(-3.0);
    assert_eq!(WetTip::of(&b).unwrap().0.roundness, 0.05);
    b.tip_roundness = None;
    b.tip_id = "bristle".into();
    assert!(WetTip::of(&b).unwrap().0.mask.is_some());
}

/// Spec 58 C (happypaint v0.198): a wash's wall keeps paint inside the
/// region it filled; without it the same paint runs past.
#[test]
fn a_wash_wall_stops_the_paint_at_the_region_edge() {
    use onepaint_brush::fluid::wash::{WashOpts, wash_field};
    let (w, h) = (400usize, 300usize);
    // The region: everything left of x = 200.
    let mask: Vec<bool> = (0..w * h).map(|i| i % w < 200).collect();
    let field = wash_field(&mask, w, h, 100, 150, &WashOpts { wobble: 0.0, ..Default::default() }).unwrap();
    let past = |walled: bool| {
        let mut sim = FluidSim::new(DOC, Rect::new(150, 120, 100, 60), false);
        if walled {
            sim.add_wall(&field);
        }
        sim.deposit(&[dab(176.0, 150.0, 2.5, 0.8, [0.1, 0.2, 0.8])], None, None);
        let mut layer = Surface::new();
        steps(&mut sim, &mut layer, 60);
        // Suspended and settled pigment right of the edge.
        (200..260).map(|x| sim.at(x, 150).1 + layer.get(x, 150)[3]).sum::<f32>()
    };
    let (open, walled) = (past(false), past(true));
    assert!(open > 0.05, "without a wall the paint runs on: {open}");
    assert!(walled < 1e-4, "the wall holds it: {walled}");
}

/// A wash lays water ahead of its pigment, band by band from the tap.
#[test]
fn a_wash_spreads_from_the_tap() {
    use onepaint_brush::fluid::WashBand;
    use onepaint_brush::fluid::wash::{WashOpts, wash_field};
    let (w, h) = (400usize, 300usize);
    let field = wash_field(&vec![true; w * h], w, h, 200, 150, &WashOpts { wobble: 0.0, ..Default::default() }).unwrap();
    let mut sim = FluidSim::new(DOC, Rect::new(150, 120, 100, 60), false);
    let band = WashBand {
        level: 1.5,
        pigment: 0.7,
        soft: 0.0,
        grade: 0.0,
        max_dist: field.max_dist,
        color: [0.8, 0.2, 0.1],
        from: -32.0,
        to: 40.0,
    };
    sim.ensure_rect(Rect::new(0, 0, 400, 300));
    sim.deposit_wash(&field, &band);
    let at = |x| sim.at(x, 150);
    // Full at the tap, the water's lead past the pigment's front, dry beyond.
    assert!(at(200).0 > 1.4 && at(200).1 > 0.6, "{:?}", at(200));
    assert!(at(245).0 > 0.0 && at(245).1 == 0.0, "water leads: {:?}", at(245));
    assert_eq!(at(280), (0.0, 0.0));
    // Water only: no pigment at all.
    let mut dry = FluidSim::new(DOC, Rect::new(0, 0, 400, 300), false);
    dry.deposit_wash(&field, &WashBand { pigment: 0.0, ..band });
    assert!(dry.at(200, 150).0 > 1.4 && dry.suspended_mass() == 0.0);
}
