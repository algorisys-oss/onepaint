//! Ported from happypaint `fill/close-gaps.test.ts` (v0.253.12).
#![allow(clippy::unwrap_used)]
use onepaint_selection::{Mask, close_gaps_region, color_match, color_match_gap};

const W: usize = 200;
const H: usize = 200;

/// 1 everywhere but a ring of line pixels with an opening `gap` px wide at
/// its right-hand side.
fn ring(r: f64, t: f64, gap: f64) -> Vec<u8> {
    let mut m = vec![1u8; W * H];
    for y in 0..H {
        for x in 0..W {
            let (dx, dy) = (x as f64 - 100.0, y as f64 - 100.0);
            let d = dx.hypot(dy);
            let opening = gap > 0.0 && dx > 0.0 && dy.abs() < gap / 2.0;
            if d >= r - t / 2.0 && d <= r + t / 2.0 && !opening {
                m[y * W + x] = 0;
            }
        }
    }
    m
}

fn plain(m: &[u8], x: i32, y: i32) -> Vec<u8> {
    let get = |x: u32, y: u32| [f32::from(m[y as usize * W + x as usize]); 4];
    let r = color_match(W as u32, H as u32, &get, x, y, 0.1, true, None).unwrap();
    r.data().iter().map(|v| u8::from(*v != 0)).collect()
}

fn count(m: &[u8]) -> usize {
    m.iter().filter(|v| **v != 0).count()
}

fn outside(m: &[u8], r: f64) -> usize {
    (0..m.len()).filter(|i| m[*i] != 0 && ((i % W) as f64 - 100.0).hypot((i / W) as f64 - 100.0) > r).count()
}

fn close(m: &[u8], x: i32, y: i32, gap: u32) -> Option<Vec<u8>> {
    close_gaps_region(m, W as u32, H as u32, x, y, gap)
}

#[test]
fn a_closed_shape_fills_as_a_plain_flood_does() {
    let m = ring(50.0, 3.0, 0.0);
    assert!(close(&m, 100, 100, 8).unwrap() == plain(&m, 100, 100));
}

#[test]
fn an_opening_smaller_than_the_gap_does_not_leak() {
    let m = ring(50.0, 3.0, 5.0);
    assert!(outside(&plain(&m, 100, 100), 52.0) > 10_000, "a plain fill leaks");
    let got = close(&m, 100, 100, 8).unwrap();
    assert_eq!(outside(&got, 52.0), 0);
    assert!(count(&got) > count(&plain(&ring(50.0, 3.0, 0.0), 100, 100)) - 40, "the inside fills up to the line");
    // It stops in the opening instead of bulging out.
    assert_eq!(outside(&close(&ring(50.0, 3.0, 8.0), 100, 100, 10).unwrap(), 52.0), 0);
}

#[test]
fn an_opening_wider_than_the_gap_still_leaks() {
    assert!(outside(&close(&ring(50.0, 3.0, 14.0), 100, 100, 6).unwrap(), 52.0) > 10_000);
}

#[test]
fn growing_back_does_not_cross_a_one_pixel_diagonal() {
    let mut m = vec![1u8; W * H];
    (0..W).for_each(|i| m[i * W + i] = 0);
    let got = close(&m, 150, 20, 8).unwrap();
    assert!((0..got.len()).all(|i| got[i] == 0 || i / W <= i % W));
    // Only the sharp tip at the corner, narrower than the gap, stays empty.
    assert!(count(&plain(&m, 150, 20)) - count(&got) <= 4);
}

#[test]
fn a_tap_right_next_to_the_line_works() {
    let got = close(&ring(50.0, 3.0, 5.0), 100, 100 - 46, 8).unwrap();
    assert_eq!((got[100 * W + 100], outside(&got, 52.0)), (1, 0));
}

#[test]
fn an_area_narrower_than_the_gap_is_left_to_the_plain_fill() {
    let mut m = vec![1u8; W * H];
    for x in 0..W {
        m[90 * W + x] = 0;
        m[95 * W + x] = 0;
    }
    assert!(close(&m, 100, 92, 10).is_none());
    let get = |x: u32, y: u32| [f32::from(m[y as usize * W + x as usize]); 4];
    let r = color_match_gap(W as u32, H as u32, &get, 100, 92, 0.1, None, 10).unwrap();
    assert_eq!(count(r.data()), 4 * W, "the channel, plainly");
}

#[test]
fn no_gap_is_a_plain_fill_and_a_bad_seed_is_refused() {
    let m = ring(50.0, 3.0, 5.0);
    assert!(close(&m, 100, 100, 0).unwrap() == plain(&m, 100, 100));
    let m = ring(50.0, 3.0, 0.0);
    assert!(close(&m, -1, 5, 8).is_none());
    assert!(close(&m, 150, 100, 8).is_none(), "on the line");
}

/// The selection's edge is not a line: the fill reaches it, and stays inside.
#[test]
fn the_selection_clips_the_region_after_the_flood() {
    let m = ring(50.0, 3.0, 5.0);
    let get = |x: u32, y: u32| [f32::from(m[y as usize * W + x as usize]); 4];
    let sel = Mask::from_vec(W as u32, H as u32, (0..W * H).map(|i| if i % W < 100 { 255 } else { 0 }).collect());
    let r = color_match_gap(W as u32, H as u32, &get, 80, 100, 0.1, Some(&sel), 8).unwrap();
    assert_eq!((r.get(99, 100), r.get(100, 100), r.get(20, 100)), (255, 0, 0));
    assert!(color_match_gap(W as u32, H as u32, &get, 120, 100, 0.1, Some(&sel), 8).is_none(), "seed outside it");
}
