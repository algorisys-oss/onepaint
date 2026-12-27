//! The Rotate, Scale and Reflect tools (happypaint v0.259.1,
//! `transform-tools.ts`): the selection turns, grows or mirrors about a
//! reference point by how far the drag goes around, out from or across it.
//! Pure: the affine map a drag means.

use onepaint_stroke::bezier::{Affine, Pt};
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI};

/// Shift's step for Rotate: 15°, as the rotate knob.
const ROT_STEP: f64 = PI / 12.0;
/// Closer than this to the reference point a drag has no direction or size.
const MIN_ARM: f64 = 1.0;

/// The linear part `[a c; b d]` about `o`.
pub fn about(o: Pt, a: f64, b: f64, c: f64, d: f64) -> Affine {
    Affine { a, b, c, d, e: o[0] - a * o[0] - c * o[1], f: o[1] - b * o[0] - d * o[1] }
}

/// The turn from the press to the cursor around `o`, and its angle.
pub fn rotate_tool_map(o: Pt, start: Pt, p: Pt, snap: bool) -> (Affine, f64) {
    let arm = |q: Pt| [q[0] - o[0], q[1] - o[1]];
    let (s, q) = (arm(start), arm(p));
    if s[0].hypot(s[1]) < MIN_ARM || q[0].hypot(q[1]) < MIN_ARM {
        return (Affine::default(), 0.0);
    }
    let raw = q[1].atan2(q[0]) - s[1].atan2(s[0]);
    // The shortest way round, so a snap rounds the visible turn.
    let mut angle = raw.sin().atan2(raw.cos());
    if snap {
        angle = (angle / ROT_STEP).round() * ROT_STEP;
    }
    let (sin, cos) = angle.sin_cos();
    (about(o, cos, sin, -sin, cos), angle)
}

/// How much further from `o` the cursor is than the press was: the same both
/// ways with Shift (`uniform`), else each axis by its own ratio. A press too
/// close to an axis to measure it follows the other one. Returns the map and
/// the two factors.
pub fn scale_tool_map(o: Pt, start: Pt, p: Pt, uniform: bool) -> (Affine, f64, f64) {
    let (ax, ay) = (start[0] - o[0], start[1] - o[1]);
    let d0 = ax.hypot(ay);
    if d0 < MIN_ARM {
        return (Affine::default(), 1.0, 1.0);
    }
    let even = (p[0] - o[0]).hypot(p[1] - o[1]) / d0;
    let (mut sx, mut sy) = (even, even);
    if !uniform {
        let (ok_x, ok_y) = (ax.abs() >= MIN_ARM * 4.0, ay.abs() >= MIN_ARM * 4.0);
        if ok_x {
            sx = (p[0] - o[0]) / ax;
        }
        if ok_y {
            sy = (p[1] - o[1]) / ay;
        }
        match (ok_x, ok_y) {
            (true, false) => sy = sx.abs(),
            (false, true) => sx = sy.abs(),
            _ => {}
        }
    }
    (about(o, sx, 0.0, 0.0, sy), sx, sy)
}

/// The mirror across the line through `o` towards the cursor, and the line's
/// angle (snapped to 45° with Shift).
pub fn reflect_tool_map(o: Pt, p: Pt, snap: bool) -> (Affine, f64) {
    let (dx, dy) = (p[0] - o[0], p[1] - o[1]);
    let mut axis = if dx.hypot(dy) < MIN_ARM { FRAC_PI_2 } else { dy.atan2(dx) };
    if snap {
        axis = (axis / FRAC_PI_4).round() * FRAC_PI_4;
    }
    let (s2, c2) = (2.0 * axis).sin_cos();
    (about(o, c2, s2, s2, -c2), axis)
}
