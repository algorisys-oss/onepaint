//! Pigment model 2 (happypaint v0.257.0): spectral Kubelka-Munk mixing after
//! spectral.js 3.0.0 (MIT, (c) 2025 Ronald van Wijnen; see
//! `THIRD_PARTY_NOTICES.md`), its 38 bands rebinned to 16 by happypaint.
//!
//! 1. Linear sRGB to a reflectance curve built from seven base paints.
//! 2. Per band, K/S = (1 - R)^2 / 2R averaged by concentration (the mix
//!    weight times the colour's luminance, so a dark paint doesn't swamp what
//!    it touches), then back to R.
//! 3. Spectrum to XYZ (CIE 1931 x D65) to linear sRGB.
//! 4. Each colour's own round-trip error is added back by its concentration,
//!    so an unmixed colour comes back as itself.
//!
//! The data is generated: regenerate it only with a new model version.

use super::{l2s, s2l};

pub const BANDS: usize = 16;
/// Reflectance floor; the ceiling is 1, as K/S to R only inverts up to 1.
const R_MIN: f64 = 1e-4;
const Y_MIN: f64 = 1e-6;

/// Reflectance of the base paints: white, cyan, magenta, yellow, red, green, blue.
#[rustfmt::skip]
pub const BASE: [[f64; BANDS]; 7] = [
    [1.00116069, 1.0011572, 1.00110877, 1.00085281, 1.00040652, 1.00003622, 0.999756666, 0.999765683, 0.999960368, 1.00025352, 1.00045189, 1.0005162, 1.00053935, 1.00054419, 1.00054488, 1.00054499],
    [0.97058875, 0.970926943, 0.974951727, 0.985939006, 0.993319191, 0.995470363, 0.995372192, 0.989226084, 0.929614171, 0.249256035, 0.0268991897, 0.0172506701, 0.0149907383, 0.0145717152, 0.0145138685, 0.0145041258],
    [0.990672541, 0.99057739, 0.989078845, 0.966681146, 0.624931566, 0.09609435, 0.0235553681, 0.0306779621, 0.140713064, 0.756642764, 0.953133763, 0.967793283, 0.971474124, 0.972168345, 0.97226457, 0.972280784],
    [0.0210544, 0.0212474398, 0.0242487224, 0.0620479733, 0.386967106, 0.854628736, 0.968114234, 0.984420683, 0.986586649, 0.986252084, 0.985325931, 0.984908939, 0.984744356, 0.984708853, 0.984703758, 0.984702897],
    [0.0315563228, 0.0311732039, 0.0266465442, 0.0145989992, 0.00675859357, 0.00452659981, 0.00458557643, 0.0106443498, 0.0697793703, 0.751351139, 0.973446409, 0.982983634, 0.985215685, 0.985629461, 0.985686581, 0.985696201],
    [0.00955711638, 0.00965464874, 0.011190634, 0.0341198355, 0.378309823, 0.903673429, 0.976156049, 0.968911146, 0.858277797, 0.244340579, 0.0474959338, 0.0326700498, 0.0289434636, 0.0282404339, 0.0281429822, 0.028126561],
    [0.97940273, 0.979213428, 0.976269394, 0.939042756, 0.614536309, 0.144507861, 0.0315718204, 0.015521895, 0.0134803884, 0.0139839185, 0.0150554369, 0.0155305437, 0.0157177248, 0.0157580784, 0.0157638685, 0.0157648474],
];

/// CIE 1931 colour-matching functions x D65, per band (rows X, Y, Z).
#[rustfmt::skip]
pub const CMF: [[f64; BANDS]; 3] = [
    [0.000284101899, 0.0167677414, 0.0578458606, 0.0908753718, 0.0137868283, 0.00145570937, 0.0518279913, 0.0989295606, 0.152523549, 0.261596099, 0.121535561, 0.0569421721, 0.0227856042, 0.00226731023, 0.000671602976, 6.90271365e-05],
    [8.04961303e-06, 0.00048939852, 0.00323373458, 0.0207845234, 0.0366677624, 0.0847329436, 0.252489845, 0.192108856, 0.165637558, 0.159914184, 0.0525025552, 0.0219627503, 0.00838078563, 0.000819599414, 0.000242528138, 2.49269609e-05],
    [0.00134182381, 0.0803451105, 0.287010345, 0.522239422, 0.137070741, 0.0442832877, 0.0140607595, 0.00123050983, 0.000340984315, 0.000189272212, 1.97077862e-05, 1.58401259e-06, 0.0, 0.0, 0.0, 0.0],
];

/// XYZ (D65) to linear sRGB.
#[rustfmt::skip]
pub const XYZ_TO_RGB: [[f64; 3]; 3] = [
    [3.24096994, -1.53738318, -0.49861076],
    [-0.969243636, 1.8759675, 0.0415550574],
    [0.0556300797, -0.203976959, 1.05697151],
];

fn reflectance(l: [f64; 3]) -> [f64; BANDS] {
    let w = l[0].min(l[1]).min(l[2]);
    let [r, g, b] = l.map(|v| v - w);
    let k = [w, g.min(b), r.min(b), r.min(g), (r - b).min(r - g).max(0.0), (g - b).min(g - r).max(0.0), (b - g).min(b - r).max(0.0)];
    std::array::from_fn(|i| k.iter().zip(&BASE).map(|(k, p)| k * p[i]).sum::<f64>().clamp(R_MIN, 1.0))
}

fn xyz(r: &[f64; BANDS]) -> [f64; 3] {
    CMF.map(|c| c.iter().zip(r).map(|(c, r)| c * r).sum())
}

fn to_linear(x: [f64; 3]) -> [f64; 3] {
    XYZ_TO_RGB.map(|m| m[0] * x[0] + m[1] * x[1] + m[2] * x[2])
}

/// Subtractive mix of two straight sRGB colours; `t` is `b`'s share.
pub(crate) fn mix64(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    let t = t.clamp(0.0, 1.0);
    let (la, lb) = (a.map(s2l), b.map(s2l));
    let (ra, rb) = (reflectance(la), reflectance(lb));
    let (xa, xb) = (xyz(&ra), xyz(&rb));
    let (ca, cb) = ((1.0 - t) * xa[1].max(Y_MIN), t * xb[1].max(Y_MIN));
    let ct = ca + cb;
    let ks = |r: f64| (1.0 - r) * (1.0 - r) / (2.0 * r);
    let rm: [f64; BANDS] = std::array::from_fn(|i| {
        let k = (ks(ra[i]) * ca + ks(rb[i]) * cb) / ct;
        1.0 + k - (k * k + 2.0 * k).sqrt()
    });
    let (o, ea, eb) = (to_linear(xyz(&rm)), to_linear(xa), to_linear(xb));
    std::array::from_fn(|c| l2s(o[c] + (ca * (la[c] - ea[c]) + cb * (lb[c] - eb[c])) / ct))
}
