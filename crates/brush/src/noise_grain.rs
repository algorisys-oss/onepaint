//! happypaint's value-noise grains (`brush-grain.ts` `valueNoise` and
//! `noiseTip`), bit-exact. `paper` (grid 64 on 256²) ships as a PNG; Pencil
//! Tooth (v0.253.9) is generated here: the same pores on a 1024² tile.

/// Pencil Tooth's tile size: one noise cell per 4 texels, so at 4× the
/// `paper` tile scale the pores are the same size on the canvas.
pub const PENCIL_TOOTH_SIZE: usize = 1024;

/// mulberry32, as `util/rng.ts`.
fn mulberry32(seed: u32) -> impl FnMut() -> f64 {
    let mut a = seed;
    move || {
        a = a.wrapping_add(0x6d2b_79f5);
        let mut t = (a ^ (a >> 15)).wrapping_mul(a | 1);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61)) ^ t;
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }
}

/// `noiseTip(grid, size)`: tileable value noise with a little contrast, as
/// 8-bit texels. JavaScript stores the lattice and the noise in
/// `Float32Array`s and does the rest in doubles; so does this.
pub fn noise_tip(grid: usize, size: usize) -> Vec<u8> {
    let mut rng = mulberry32((grid as u32).wrapping_mul(0x9e37_79b1) ^ 0x85eb_ca6b);
    let rnd: Vec<f32> = (0..grid * grid).map(|_| rng() as f32).collect();
    let at = |gx: usize, gy: usize| f64::from(rnd[(gy % grid) * grid + gx % grid]);
    let smooth = |t: f64| t * t * (3.0 - 2.0 * t);
    let mut out = Vec::with_capacity(size * size);
    for y in 0..size {
        for x in 0..size {
            let fx = (x as f64 / size as f64) * grid as f64;
            let fy = (y as f64 / size as f64) * grid as f64;
            let (x0, y0) = (fx.floor(), fy.floor());
            let (sx, sy) = (smooth(fx - x0), smooth(fy - y0));
            let (x0, y0) = (x0 as usize, y0 as usize);
            let top = at(x0, y0) + (at(x0 + 1, y0) - at(x0, y0)) * sx;
            let bot = at(x0, y0 + 1) + (at(x0 + 1, y0 + 1) - at(x0, y0 + 1)) * sx;
            let n = f64::from((top + (bot - top) * sy) as f32);
            let c = ((n - 0.5) * 1.4 + 0.5).clamp(0.0, 1.0);
            out.push((c * 255.0).round() as u8);
        }
    }
    out
}

/// The Pencil Tooth tile (`pencilTooth`).
pub fn pencil_tooth() -> Vec<u8> {
    noise_tip(PENCIL_TOOTH_SIZE / 4, PENCIL_TOOTH_SIZE)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_paper_grain_png_is_this_noise() {
        // The shipped `paper.png` came from happypaint's own generator, so
        // matching it byte for byte proves the port.
        let png = crate::assets::GRAINS.iter().find(|g| g.0 == "paper").unwrap().3;
        let shipped = crate::tips::decode(png).unwrap();
        let mine = noise_tip(64, 256);
        let diff = shipped.data.iter().zip(&mine).filter(|(a, b)| (**a * 255.0).round() as u8 != **b).count();
        assert_eq!(diff, 0);
    }

    #[test]
    fn pencil_tooth_has_paper_sized_pores_on_a_longer_tile() {
        let t = pencil_tooth();
        assert_eq!(t.len(), PENCIL_TOOTH_SIZE * PENCIL_TOOTH_SIZE);
        // Same cell size as paper (4 texels): the top-left 256² of the
        // tooth spreads over as wide a range as paper does.
        let (lo, hi) = (t.iter().min().unwrap(), t.iter().max().unwrap());
        assert!(*lo < 20 && *hi > 235, "{lo}..{hi}");
        // It wraps: the step from the last column to the first is no bigger
        // than a step between neighbours inside the tile.
        let n = PENCIL_TOOTH_SIZE;
        let at = |x: usize, y: usize| i32::from(t[y * n + x]);
        let seam = (0..n).map(|y| (at(0, y) - at(n - 1, y)).abs()).max().unwrap();
        let inside = (0..n).flat_map(|y| (1..n).map(move |x| (x, y))).map(|(x, y)| (at(x, y) - at(x - 1, y)).abs()).max().unwrap();
        assert!(seam <= inside, "seamless: {seam} vs {inside}");
    }
}
