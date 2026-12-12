//! The pen pressure along a freehand stroke, by arc length (happypaint
//! v0.228.3, `engine/stroke/pressure-profile.ts`), so a stroke re-drawn as an
//! ideal shape keeps the hand's pressure.
//!
//! QuickShape (hold to snap to a line, ellipse, rectangle, polygon) and the
//! Hard perspective line replace the stroke with a clean one. Each point of
//! the new path takes the pressure found at the same *fraction* of the
//! original stroke's length: a light stroke stays light, and a taper at the
//! end stays at the end.

/// Pressure samples with their cumulative arc length.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PressureProfile {
    len: Vec<f64>,
    p: Vec<f64>,
    last: Option<[f64; 2]>,
}

impl PressureProfile {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a point of the stroke as painted. A pressure that isn't a number
    /// is ignored; others are clamped to 0..=1.
    pub fn add(&mut self, x: f64, y: f64, pressure: f64) {
        if !pressure.is_finite() {
            return;
        }
        let d = self.last.map_or(0.0, |l| (x - l[0]).hypot(y - l[1]));
        self.len.push(self.len.last().copied().unwrap_or(0.0) + d);
        self.p.push(pressure.clamp(0.0, 1.0));
        self.last = Some([x, y]);
    }

    pub fn is_empty(&self) -> bool {
        self.p.is_empty()
    }

    /// Pressure at fraction `f` (0..=1) of the stroke's length, or `None`
    /// without samples. A single sample, or a stroke with no length, gives
    /// the mean.
    pub fn at(&self, f: f64) -> Option<f64> {
        let n = self.p.len();
        if n == 0 {
            return None;
        }
        let total = self.len[n - 1];
        if n == 1 || total <= 0.0 {
            return Some(self.p.iter().sum::<f64>() / n as f64);
        }
        let s = f.clamp(0.0, 1.0) * total;
        let (mut lo, mut hi) = (0, n - 1);
        while hi - lo > 1 {
            let mid = (lo + hi) / 2;
            if self.len[mid] <= s {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let span = self.len[hi] - self.len[lo];
        let t = if span > 0.0 { (s - self.len[lo]) / span } else { 0.0 };
        Some(self.p[lo] + (self.p[hi] - self.p[lo]) * t)
    }
}

/// One pressure per point of `path`, from the profile at the same fraction of
/// length; `fallback` (full pressure) without a profile or samples (the
/// Shape tool, which has no stroke to copy).
pub fn path_pressures(path: &[[f64; 2]], profile: Option<&PressureProfile>, fallback: f64) -> Vec<f64> {
    let Some(pr) = profile.filter(|p| !p.is_empty()) else { return vec![fallback; path.len()] };
    let mut cum = Vec::with_capacity(path.len());
    let mut acc = 0.0;
    for (i, p) in path.iter().enumerate() {
        if i > 0 {
            acc += (p[0] - path[i - 1][0]).hypot(p[1] - path[i - 1][1]);
        }
        cum.push(acc);
    }
    cum.iter().map(|c| pr.at(if acc > 0.0 { c / acc } else { 0.0 }).unwrap_or(fallback)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn interpolates_by_fraction_of_arc_length() {
        let mut pr = PressureProfile::new();
        pr.add(0.0, 0.0, 0.2);
        pr.add(10.0, 0.0, 0.4);
        pr.add(30.0, 0.0, 0.8);
        assert!(close(pr.at(0.0).unwrap(), 0.2) && close(pr.at(1.0).unwrap(), 0.8));
        assert!(close(pr.at(1.0 / 3.0).unwrap(), 0.4), "10 of 30");
        assert!(close(pr.at(2.0 / 3.0).unwrap(), 0.6), "halfway from 10 to 30");
    }

    #[test]
    fn a_light_stroke_redrawn_as_a_shape_stays_light() {
        let mut pr = PressureProfile::new();
        for i in 0..=20 {
            pr.add(i as f64 * 5.0, (i as f64).sin() * 3.0, 0.25);
        }
        for p in path_pressures(&[[0.0, 0.0], [50.0, 0.0], [100.0, 0.0]], Some(&pr), 1.0) {
            assert!(close(p, 0.25));
        }
    }

    #[test]
    fn a_taper_at_the_end_stays_at_the_end() {
        let mut pr = PressureProfile::new();
        pr.add(0.0, 0.0, 0.9);
        pr.add(80.0, 0.0, 0.9);
        pr.add(100.0, 0.0, 0.1);
        let out = path_pressures(&[[0.0, 0.0], [400.0, 0.0], [500.0, 0.0]], Some(&pr), 1.0);
        assert!(close(out[0], 0.9) && close(out[1], 0.9) && close(out[2], 0.1), "{out:?}");
    }

    #[test]
    fn no_samples_falls_back_and_junk_is_ignored() {
        let mut pr = PressureProfile::new();
        assert_eq!(path_pressures(&[[0.0, 0.0], [1.0, 0.0]], Some(&pr), 1.0), vec![1.0, 1.0]);
        assert_eq!(path_pressures(&[[0.0, 0.0]], None, 1.0), vec![1.0]);
        pr.add(0.0, 0.0, f64::NAN);
        assert_eq!(pr.at(0.5), None);
        pr.add(0.0, 0.0, 0.3);
        assert!(close(pr.at(0.7).unwrap(), 0.3), "a single sample (a press with no move)");
    }
}
