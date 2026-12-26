#![allow(clippy::unwrap_used)]
use onepaint_color::pigment::{PigmentModel, pigment_mix};

#[derive(serde::Deserialize)]
struct Case {
    a: [f32; 3],
    b: [f32; 3],
    t: f32,
    o: [f32; 3],
}

#[test]
fn matches_happypaint_goldens() {
    let cases: Vec<Case> = serde_json::from_str(include_str!("fixtures/pigment.json")).unwrap();
    assert!(cases.len() > 500);
    let mut worst = 0.0f32;
    for c in &cases {
        let o = pigment_mix(c.a, c.b, c.t);
        for (x, y) in o.iter().zip(c.o) {
            worst = worst.max((x - y).abs());
        }
    }
    assert!(worst < 1e-5, "max error {worst}");
}

#[test]
fn yellow_and_blue_make_green() {
    let o = pigment_mix([1.0, 1.0, 0.0], [0.0, 0.0, 1.0], 0.5);
    assert!(o[1] > o[0] && o[1] > o[2], "{o:?}");
}

#[test]
fn same_colour_round_trips() {
    for c in [[0.9f32, 0.3, 0.1], [0.2, 0.6, 0.8]] {
        let o = pigment_mix(c, c, 0.37);
        for (x, y) in o.iter().zip(c) {
            assert!((x - y).abs() < 1e-4);
        }
    }
}

// ── Model 2 (happypaint `pigment-spectral.test.ts`) ──

fn hex(h: u32) -> [f32; 3] {
    [16, 8, 0].map(|s| ((h >> s) & 255) as f32 / 255.0)
}

#[test]
fn the_spectral_model_matches_happypaint() {
    let cases: Vec<Case> = serde_json::from_str(include_str!("fixtures/pigment-spectral.json")).unwrap();
    assert!(cases.len() > 500);
    for c in cases {
        let o = PigmentModel::Spectral.mix(c.a, c.b, c.t);
        for k in 0..3 {
            assert!((o[k] - c.o[k]).abs() < 1e-5, "{:?}+{:?}@{}: {o:?} vs {:?}", c.a, c.b, c.t, c.o);
        }
    }
}

#[test]
fn a_spectral_mix_keeps_unmixed_colours_and_mixes_like_paint() {
    let m = |a, b, t| PigmentModel::Spectral.mix(a, b, t);
    for c in [[0.0; 3], [1.0; 3], [1.0, 0.0, 0.0], [0.2, 0.6, 0.8]] {
        for o in [m(c, c, 0.4), m(c, hex(0xffd400), 0.0), m(hex(0xffd400), c, 1.0)] {
            assert!(o.iter().zip(c).all(|(a, b)| (a - b).abs() < 1e-6), "{c:?} -> {o:?}");
        }
    }
    let by = m(hex(0x1f3fbf), hex(0xffd400), 0.5);
    assert!(by[1] > by[0] && by[1] > by[2], "blue and yellow make a green: {by:?}");
    let ky = m(hex(0x101010), hex(0xffd400), 0.5);
    assert!(ky[0].max(ky[1]) > 0.45 && ky[2] < ky[0] * 0.5, "black and yellow, an olive: {ky:?}");
    let nw = m(hex(0x14205a), hex(0xffffff), 0.5);
    assert!(nw[2] > nw[0] + 0.2 && nw[2] < 0.9, "navy and white, a mid blue: {nw:?}");
    assert!(m(hex(0xe02020), hex(0xffd400), 0.5)[1] > 0.3, "red and yellow, an orange");
}

#[test]
fn only_a_2_picks_the_spectral_model() {
    for v in [None, Some(0), Some(1), Some(3)] {
        assert_eq!(PigmentModel::from_number(v), PigmentModel::Classic);
    }
    assert_eq!(PigmentModel::from_number(Some(2)), PigmentModel::Spectral);
    let (a, b) = (hex(0x1f3fbf), hex(0xffd400));
    assert_eq!(PigmentModel::Classic.mix(a, b, 0.5), pigment_mix(a, b, 0.5));
}
