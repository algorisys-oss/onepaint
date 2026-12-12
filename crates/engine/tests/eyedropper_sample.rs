#![allow(clippy::unwrap_used)]
//! happypaint v0.240.4 (`pick-average.test.ts`): the eyedropper averages a
//! square, weighting by alpha, clipped to the canvas.
use onepaint_color::Rgba;
use onepaint_engine::*;

fn session(fill: impl Fn(i32, i32) -> Option<[f32; 4]>) -> Session {
    let mut d = onepaint_doc::Document::new_in(40, 40, None, onepaint_doc::Depth::Rgba8);
    d.root.clear();
    let mut l = onepaint_doc::Layer::new("ink");
    for y in 0..40 {
        for x in 0..40 {
            if let Some(p) = fill(x, y) {
                l.pixels.set(x, y, p);
            }
        }
    }
    d.root.push(onepaint_doc::Node::Layer(l));
    Session::from_document(d)
}

#[test]
fn one_fleck_moves_the_mean_by_its_share() {
    // 8-bit documents hold sRGB values: paper 200/255, a fleck 120/255 at (10, 10).
    let (paper, fleck) = (200.0 / 255.0, 120.0 / 255.0);
    let s = session(|x, y| Some(if (x, y) == (10, 10) { [fleck, fleck, fleck, 1.0] } else { [paper, paper, paper, 1.0] }));
    let point = s.sample_color_sized(10, 10, 1).unwrap();
    assert!((point.r - fleck).abs() < 1e-3);
    let five = s.sample_color_sized(10, 10, 5).unwrap();
    assert!((five.r - (paper * 24.0 + fleck) / 25.0).abs() < 1e-3, "{}", five.r);
    assert_eq!(s.sample_color(10, 10).unwrap(), point, "sample_color is a point pick");
}

#[test]
fn transparent_pixels_do_not_grey_the_colour_and_the_square_is_clipped() {
    // Red on the left half only.
    let s = session(|x, _| (x < 20).then_some([1.0, 0.0, 0.0, 1.0]));
    let c = s.sample_color_sized(19, 10, 11).unwrap();
    assert!((c.r - 1.0).abs() < 1e-4 && c.g.abs() < 1e-4, "{c:?}");
    assert_eq!(s.sample_color_sized(30, 10, 5), None, "all transparent: nothing to pick");
    // At the corner the square is clipped to the canvas, not padded.
    assert!(s.sample_color_sized(0, 0, 11).is_some());
    assert_eq!(s.sample_color_sized(-1, 0, 5), None);
    let _ = Rgba::WHITE;
}
