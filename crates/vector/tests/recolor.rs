//! Recolour Artwork (happypaint v0.246.0 `recolor-artwork.test.ts`).

use onepaint_stroke::bezier::{Gradient, GradientStop, PathAnchor, PathFill, PathSpec, PathStroke, StrokeKind, Subpath};
use onepaint_vector::recolor::*;
use std::collections::HashMap;

const RED: Rgb = [1.0, 0.0, 0.0];
const BLUE: Rgb = [0.0, 0.0, 1.0];
const GREY: Rgb = [0.5, 0.5, 0.5];

fn sq() -> Vec<Subpath> {
    vec![Subpath { anchors: vec![PathAnchor::corner(0.0, 0.0), PathAnchor::corner(1.0, 0.0), PathAnchor::corner(1.0, 1.0)], closed: true }]
}
fn stroke(color: Rgb) -> PathStroke {
    PathStroke { kind: Some(StrokeKind::Plain), brush_id: "x".into(), size: 2.0, color, opacity: 0.5, ..Default::default() }
}
fn shape(fill: Option<Rgb>, st: Option<Rgb>, fill_sw: Option<&str>) -> PathSpec {
    PathSpec {
        subpaths: sq(),
        fill: fill.map(|c| PathFill { color: c, opacity: 0.8, swatch: fill_sw.map(Into::into), ..Default::default() }),
        stroke: st.map(stroke),
        ..Default::default()
    }
}
fn grad(a: Rgb, b: Rgb) -> PathSpec {
    let stop = |offset, color, opacity| GradientStop { offset, color, opacity, ..Default::default() };
    PathSpec {
        subpaths: sq(),
        fill: Some(PathFill {
            color: a,
            opacity: 1.0,
            gradient: Some(Gradient { stops: vec![stop(0.0, a, 1.0), stop(1.0, b, 0.5)], ..Default::default() }),
            ..Default::default()
        }),
        ..Default::default()
    }
}
fn hex(c: Rgb) -> String {
    key_hex(color_key(c))
}
fn k(h: &str) -> ColorKey {
    let v = u32::from_str_radix(&h[1..], 16).expect("hex");
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}
fn map(pairs: &[(&str, Rgb)]) -> HashMap<ColorKey, Rgb> {
    pairs.iter().map(|(h, c)| (k(h), *c)).collect()
}
const NONE: HslShift = HslShift { hue: 0.0, saturation: 0.0, lightness: 0.0 };

#[test]
fn collect_groups_by_8_bit_colour_most_used_first() {
    let rows = collect_colors(&[
        shape(Some(RED), Some(BLUE), None),
        shape(Some(RED), None, None),
        shape(Some([1.0, 1e-6, 0.0]), Some(GREY), None),
        grad(BLUE, RED),
    ]);
    let got: Vec<(String, usize)> = rows.iter().map(|r| (key_hex(r.key), r.uses)).collect();
    assert_eq!(got, [("#ff0000".to_string(), 4), ("#0000ff".into(), 2), ("#808080".into(), 1)]);
}

#[test]
fn a_gradient_counts_its_stops_and_nothing_is_empty() {
    assert_eq!(collect_colors(&[grad(BLUE, BLUE)]).iter().map(|r| r.uses).collect::<Vec<_>>(), [2]);
    assert!(collect_colors(&[]).is_empty());
}

#[test]
fn remap_swaps_fills_and_strokes_keeping_opacity() {
    let a = &remap_colors(&[shape(Some(RED), Some(RED), None)], &map(&[("#ff0000", BLUE)]))[0];
    assert_eq!(a.fill, Some(PathFill { color: BLUE, opacity: 0.8, ..Default::default() }));
    assert_eq!(a.stroke, Some(stroke(BLUE)));
    assert_eq!(a.subpaths, sq());
}

#[test]
fn remap_recolours_gradient_stops_and_the_mirror_colour() {
    let g = &remap_colors(&[grad(RED, BLUE)], &map(&[("#ff0000", GREY)]))[0];
    let f = g.fill.as_ref().expect("fill");
    let stops = &f.gradient.as_ref().expect("gradient").stops;
    assert_eq!(stops.iter().map(|s| s.color).collect::<Vec<_>>(), [GREY, BLUE]);
    assert_eq!(f.color, GREY);
    assert_eq!(stops[1].opacity, 0.5);
}

#[test]
fn a_changed_part_leaves_its_swatch() {
    let out = remap_colors(&[shape(Some(RED), None, Some("S")), shape(Some(BLUE), None, Some("S"))], &map(&[("#ff0000", GREY)]));
    assert_eq!(out[0].fill.as_ref().and_then(|f| f.swatch.clone()), None);
    assert_eq!(out[1].fill.as_ref().and_then(|f| f.swatch.as_deref()), Some("S"));
}

#[test]
fn nothing_matched_is_unchanged() {
    let s = shape(Some(RED), None, None);
    assert_eq!(remap_colors(std::slice::from_ref(&s), &map(&[("#00ff00", BLUE)]))[0], s);
    assert_eq!(remap_colors(std::slice::from_ref(&s), &map(&[("#ff0000", RED)]))[0], s);
}

#[test]
fn two_thousand_shapes_in_well_under_a_frame() {
    let specs: Vec<PathSpec> = (0..2000).map(|i| if i % 3 != 0 { shape(Some(RED), Some(BLUE), None) } else { grad(RED, GREY) }).collect();
    let m = map(&[("#ff0000", BLUE), ("#0000ff", GREY), ("#808080", RED)]);
    let mut best = f64::INFINITY;
    for _ in 0..3 {
        let t0 = std::time::Instant::now();
        let out = remap_colors(&specs, &m);
        let rows = collect_colors(&specs);
        assert!(out.len() == 2000 && rows.len() == 3);
        best = best.min(t0.elapsed().as_secs_f64() * 1000.0);
    }
    let budget = if cfg!(debug_assertions) { 160.0 } else { 16.0 };
    assert!(best < budget, "{best} ms");
}

#[test]
fn hsl_round_trips() {
    for c in [RED, BLUE, GREY, [0.2, 0.7, 0.4], [0.9, 0.85, 0.1]] {
        let [h, s, l] = rgb_to_hsl(c);
        let back = hsl_to_rgb(h, s, l);
        for i in 0..3 {
            assert!((back[i] - c[i]).abs() < 1e-6, "{c:?} → {back:?}");
        }
    }
}

#[test]
fn a_hue_turn_takes_red_to_green_and_greys_stay() {
    assert_eq!(hex(shift_color(RED, HslShift { hue: 120.0, ..NONE })), "#00ff00");
    assert_eq!(hex(shift_color(GREY, HslShift { hue: 90.0, ..NONE })), "#808080");
}

#[test]
fn saturation_and_lightness_move_toward_their_ends() {
    assert_eq!(hex(shift_color(RED, HslShift { saturation: -100.0, ..NONE })), "#808080");
    assert_eq!(hex(shift_color(RED, HslShift { lightness: 100.0, ..NONE })), "#ffffff");
    assert_eq!(hex(shift_color(RED, HslShift { lightness: -100.0, ..NONE })), "#000000");
    // Red is l = 0.5; +50 → 0.75 → #ff8080.
    assert_eq!(hex(shift_color(RED, HslShift { lightness: 50.0, ..NONE })), "#ff8080");
}

#[test]
fn planned_map_picks_then_shifts_and_leaves_out_the_unchanged() {
    let rows = collect_colors(&[shape(Some(RED), Some(BLUE), None)]);
    assert!(planned_map(&rows, &HashMap::new(), NONE).is_empty());
    let m = planned_map(&rows, &map(&[("#ff0000", GREY)]), NONE);
    assert_eq!(m.keys().copied().collect::<Vec<_>>(), [k("#ff0000")]);
    let turned = planned_map(&rows, &HashMap::new(), HslShift { hue: 120.0, ..NONE });
    assert_eq!(hex(turned[&k("#ff0000")]), "#00ff00");
    assert_eq!(hex(turned[&k("#0000ff")]), "#ff0000");
}
