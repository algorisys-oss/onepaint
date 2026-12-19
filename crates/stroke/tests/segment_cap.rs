#![allow(clippy::unwrap_used)]
//! One long straight segment at the 0.5 px spacing floor is stamped to its
//! end (happypaint v0.252.6: the 4096-stamp cap cut panel edges at 2048 px).

use onepaint_stroke::{Sampler, StrokePoint};

#[test]
fn a_long_segment_at_the_spacing_floor_reaches_its_end() {
    let mut s = Sampler::new();
    let mut gap = |_: &StrokePoint, _: Option<(f64, f64)>| 0.1;
    s.add(StrokePoint::at(0.0, 0.0, 1.0, 0.0), &mut gap);
    let out = s.add(StrokePoint::at(10_000.0, 0.0, 1.0, 1.0), &mut gap);
    assert_eq!(out.len(), 20_000);
    assert!(out.last().unwrap().x > 9_999.0);
}
