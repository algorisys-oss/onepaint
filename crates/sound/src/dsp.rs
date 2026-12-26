//! Noise and filters.

use crate::FilterKind;

/// xorshift32: cheap, and the same sound for the same seed.
#[derive(Clone, Debug)]
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self(seed.max(1))
    }

    /// 0..1.
    pub fn unit(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        // 24 bits: all an f32 holds, so never 1.
        (x >> 8) as f32 / 16_777_216.0
    }

    pub fn white(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }

    pub fn between(&mut self, [lo, hi]: [f32; 2]) -> f32 {
        lo + (hi - lo) * self.unit()
    }
}

/// Pink noise (Paul Kellet's economy filter).
#[derive(Clone, Debug, Default)]
pub struct Pink([f32; 3]);

impl Pink {
    pub fn next(&mut self, w: f32) -> f32 {
        let p = &mut self.0;
        p[0] = 0.99765 * p[0] + w * 0.099_046;
        p[1] = 0.963 * p[1] + w * 0.296_516_4;
        p[2] = 0.57 * p[2] + w * 1.052_691_3;
        (p[0] + p[1] + p[2] + w * 0.1848) * 0.2
    }
}

/// An RBJ biquad, direct form I.
#[derive(Clone, Debug)]
pub struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    x: [f32; 2],
    y: [f32; 2],
}

impl Biquad {
    pub fn new(kind: FilterKind, hz: f32, q: f32, rate: f32) -> Self {
        let mut f = Self { b: [0.0; 3], a: [0.0; 2], x: [0.0; 2], y: [0.0; 2] };
        f.tune(kind, hz, q, rate);
        f
    }

    /// Move the filter, keeping what is ringing in it.
    pub fn tune(&mut self, kind: FilterKind, hz: f32, q: f32, rate: f32) {
        let w = std::f32::consts::TAU * hz.min(rate * 0.45) / rate;
        let (s, c) = w.sin_cos();
        let al = s / (2.0 * q);
        let a0 = 1.0 + al;
        let b = match kind {
            FilterKind::Bandpass => [al, 0.0, -al],
            FilterKind::Lowpass => [(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0],
            FilterKind::Highpass => [(1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0],
        };
        self.b = b.map(|v| v / a0);
        self.a = [-2.0 * c / a0, (1.0 - al) / a0];
    }

    pub fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.b[1] * self.x[0] + self.b[2] * self.x[1] - self.a[0] * self.y[0] - self.a[1] * self.y[1];
        self.x = [x, self.x[0]];
        self.y = [y, self.y[0]];
        y
    }
}

/// So a hard, fast scrub never clips.
pub fn soft_clip(x: f32) -> f32 {
    x / (1.0 + x.abs())
}

/// Equal-power left and right gains for `pan` −1..1.
pub fn pan(pan: f32) -> [f32; 2] {
    [(0.5 * (1.0 - pan)).sqrt(), (0.5 * (1.0 + pan)).sqrt()]
}

/// One-pole smoothing towards a target: the share covered in `n` samples.
pub fn ease(seconds: f32, n: usize, rate: f32) -> f32 {
    1.0 - (-(n as f32) / (seconds * rate)).exp()
}
