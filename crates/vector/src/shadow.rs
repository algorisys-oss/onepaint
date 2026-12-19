//! A shape's drop shadow (happypaint v0.251.0, `effects.ts`): every paint of
//! the shape drawn offscreen, its coverage blurred (a Gaussian of σ = blur/2,
//! as canvas `shadowBlur`), tinted, and composited at the offset under the
//! shape. The blur is three box passes per axis, which stays within a few
//! percent of a true Gaussian.

use onepaint_stroke::bezier::PathSpec;
use onepaint_stroke::effects::Shadow;
use tiny_skia as sk;

/// How far the shadow reaches past the shape's own paint, in document px:
/// the offset plus 1.5·blur + 1 (3σ and anti-aliasing), as happypaint
/// pads its bounds.
pub fn shadow_reach(sh: &Shadow) -> f64 {
    1.5 * sh.blur.max(0.0) + 1.0
}

/// Box radii for three passes that approximate a Gaussian of `sigma`.
fn box_radii(sigma: f64) -> [usize; 3] {
    if sigma <= 0.0 {
        return [0; 3];
    }
    // The ideal box width for n = 3 passes (Kovesi).
    let n = 3.0;
    let w_ideal = (12.0 * sigma * sigma / n + 1.0).sqrt();
    let mut wl = w_ideal.floor() as i64;
    if wl % 2 == 0 {
        wl -= 1;
    }
    let wu = wl + 2;
    let wl_f = wl as f64;
    let m = ((12.0 * sigma * sigma - n * wl_f * wl_f - 4.0 * n * wl_f - 3.0 * n) / (-4.0 * wl_f - 4.0)).round() as i64;
    let r = |i: i64| (((if i < m { wl } else { wu }) - 1) / 2).max(0) as usize;
    [r(0), r(1), r(2)]
}

/// One box pass over rows (`stride` = 1) or columns, in place, using `tmp`.
fn box_pass(a: &mut [f32], tmp: &mut [f32], w: usize, h: usize, r: usize, horizontal: bool) {
    if r == 0 {
        return;
    }
    let (lines, len) = if horizontal { (h, w) } else { (w, h) };
    let at = |line: usize, i: usize| if horizontal { line * w + i } else { i * w + line };
    let norm = 1.0 / (2 * r + 1) as f32;
    for line in 0..lines {
        // Running sum over [i - r, i + r], zero outside.
        let mut sum: f32 = (0..=r.min(len - 1)).map(|i| a[at(line, i)]).sum();
        for i in 0..len {
            tmp[i] = sum * norm;
            if i + r + 1 < len {
                sum += a[at(line, i + r + 1)];
            }
            if i >= r {
                sum -= a[at(line, i - r)];
            }
        }
        for (i, v) in tmp.iter().take(len).enumerate() {
            a[at(line, i)] = *v;
        }
    }
}

/// Gaussian-ish blur of a coverage plane.
fn blur(a: &mut [f32], w: usize, h: usize, sigma: f64) {
    let radii = box_radii(sigma);
    let mut tmp = vec![0.0f32; w.max(h)];
    for r in radii {
        box_pass(a, &mut tmp, w, h, r, true);
        box_pass(a, &mut tmp, w, h, r, false);
    }
}

/// Draw `parts`' shadow into `pm` (whose transform to device is `ts`,
/// `scale` px per document px), through `mask` when clipped. `draw_parts`
/// paints the parts into a pixmap with the given transform.
pub fn draw_shadow(
    pm: &mut sk::PixmapMut,
    sh: &Shadow,
    ts: sk::Transform,
    scale: f64,
    mask: Option<&sk::Mask>,
    parts: &[PathSpec],
    draw_parts: impl Fn(&mut sk::PixmapMut, &[PathSpec], sk::Transform),
) {
    let (w, h) = (pm.width(), pm.height());
    let sigma = sh.blur.max(0.0) / 2.0 * scale;
    let margin = (3.0 * sigma).ceil() as u32 + 2;
    let (sw, shh) = (w + 2 * margin, h + 2 * margin);
    let Some(mut scratch) = sk::Pixmap::new(sw, shh) else { return };
    // The parts moved by the offset, drawn `margin` px in from the scratch's corner.
    let moved = ts.post_translate((sh.dx * scale) as f32 + margin as f32, (sh.dy * scale) as f32 + margin as f32);
    draw_parts(&mut scratch.as_mut(), parts, moved);
    let mut a: Vec<f32> = scratch.pixels().iter().map(|p| f32::from(p.alpha()) / 255.0).collect();
    if a.iter().all(|v| *v == 0.0) {
        return;
    }
    blur(&mut a, sw as usize, shh as usize, sigma);
    let k = sh.opacity.clamp(0.0, 1.0);
    let rgb = sh.color.map(|c| c.clamp(0.0, 1.0));
    for (px, cov) in scratch.pixels_mut().iter_mut().zip(&a) {
        let al = (cov.clamp(0.0, 1.0) * k).clamp(0.0, 1.0);
        let q = |c: f32| (c * al * 255.0).round() as u8;
        let alpha = (al * 255.0).round() as u8;
        *px = sk::PremultipliedColorU8::from_rgba(q(rgb[0]).min(alpha), q(rgb[1]).min(alpha), q(rgb[2]).min(alpha), alpha)
            .unwrap_or(sk::PremultipliedColorU8::TRANSPARENT);
    }
    pm.draw_pixmap(-(margin as i32), -(margin as i32), scratch.as_ref(), &sk::PixmapPaint::default(), sk::Transform::identity(), mask);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_radii_follow_sigma() {
        assert_eq!(box_radii(0.0), [0, 0, 0]);
        let r = box_radii(4.0);
        // Three boxes whose variances add to σ².
        let var: f64 = r.iter().map(|&r| ((2 * r + 1).pow(2) as f64 - 1.0) / 12.0).sum();
        assert!((var - 16.0).abs() < 3.0, "{r:?} {var}");
    }

    #[test]
    fn blur_keeps_mass_away_from_edges() {
        let (w, h) = (64, 64);
        let mut a = vec![0.0f32; w * h];
        a[32 * w + 32] = 1.0;
        blur(&mut a, w, h, 3.0);
        let total: f32 = a.iter().sum();
        assert!((total - 1.0).abs() < 1e-4, "{total}");
        assert!(a[32 * w + 32] > a[32 * w + 36]);
    }
}
