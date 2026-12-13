//! happypaint v0.241.33–34: relief survives reopen-and-save, and files from
//! before the depth selector open as 8-bit.

use onepaint_doc::Depth;
use onepaint_formats::{depth_before_selector, pack_height};

/// What reopening a stored step gives: the decoded height, kept as f16.
fn reopen(q: u32) -> f32 {
    half::f16::from_f32(q as f32 / 65535.0 * 16.0).to_f32()
}

#[test]
fn the_faintest_relief_survives_a_save() {
    assert_eq!(pack_height(reopen(1)), 1);
    assert_eq!(pack_height(0.0), 0);
    assert_eq!(pack_height(99.0), 65535);
    assert_eq!(pack_height(-1.0), 0);
}

#[test]
fn every_half_float_in_range_packs_reopens_and_packs_the_same() {
    let mut bad = 0;
    for bits in 0..=u16::MAX {
        let v = half::f16::from_bits(bits).to_f32();
        if !(0.0..=16.0).contains(&v) {
            continue;
        }
        let q = pack_height(v);
        if pack_height(reopen(q)) != q {
            bad += 1;
        }
    }
    assert_eq!(bad, 0);
}

#[test]
fn files_before_the_depth_selector_open_as_8_bit() {
    for app in ["0.4.0", "0.10.3", "0.46.9"] {
        assert_eq!(depth_before_selector(Some(app)), Depth::Rgba8, "{app}");
    }
    for app in ["0.47.0", "0.241.32", "dev", "0.0.0-test"] {
        assert_eq!(depth_before_selector(Some(app)), Depth::Rgba16F, "{app}");
    }
    assert_eq!(depth_before_selector(None), Depth::Rgba16F);
}
