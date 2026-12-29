//! The three kinds of voice. Each adds itself to an interleaved stereo block.

use crate::dsp::{Biquad, Pink, Rng, ease, pan, soft_clip};
use crate::{FULL_SPEED, FamilyVoice, FilterKind, Pen, ScratchVoice, clamp01, voice_level};

const MAX_GRAINS: usize = 48;
const SILENT: f32 = 1e-4;

struct Grain {
    filter: Biquad,
    env: f32,
    decay: f32,
    attack: f32,
    t: f32,
    pan: [f32; 2],
}

/// A point dragged over rough paper: grains of resonant noise spawned by
/// distance, so a slow stroke ticks and a fast one blends into a rasp.
pub struct Scratch {
    v: ScratchVoice,
    rate: f32,
    rng: Rng,
    pink: [Pink; 2],
    bed: [Biquad; 2],
    body: Biquad,
    grains: Vec<Grain>,
    speed: f32,
    pressure: f32,
    dist: f32,
    next_catch: f32,
    /// Fades to 0 once stopped.
    out: f32,
    stopped: bool,
}

impl Scratch {
    pub fn new(v: ScratchVoice, rate: f32, seed: u32) -> Self {
        let bed = Biquad::new(FilterKind::Bandpass, v.bed[1], v.bed[2], rate);
        Self {
            rate,
            rng: Rng::new(seed),
            pink: Default::default(),
            bed: [bed.clone(), bed],
            body: Biquad::new(FilterKind::Lowpass, v.body[1], 0.7, rate),
            grains: Vec::with_capacity(MAX_GRAINS),
            speed: 0.0,
            pressure: 0.5,
            dist: 0.0,
            next_catch: 1.0,
            out: 1.0,
            stopped: false,
            v,
        }
    }

    pub fn stop(&mut self) {
        self.stopped = true;
    }

    pub fn silent(&self) -> bool {
        self.stopped && self.out < SILENT
    }

    fn spawn(&mut self, dry: f32) {
        let (v, r) = (self.v, &mut self.rng);
        if self.grains.len() >= MAX_GRAINS {
            self.grains.swap_remove(0);
        }
        // Most catches are small; on rough paper a few bite much harder.
        let amp = (0.25 + 0.75 * r.unit().powf(1.0 + 3.0 * v.rough) * (1.0 + v.rough)) * (0.4 + 0.6 * self.pressure) * (1.0 + 0.8 * dry);
        let hz = r.between(v.grain_hz);
        let len = r.between(v.grain_ms) * (1.0 + 0.6 * v.rough) * 0.001 * self.rate;
        let at = r.white() * v.spread;
        self.grains.push(Grain {
            filter: Biquad::new(FilterKind::Bandpass, hz, v.grain_q, self.rate),
            env: amp,
            // Down to a thousandth over its length, after a 0.3 ms attack.
            decay: (-6.9 / len.max(8.0)).exp(),
            attack: (0.0003 * self.rate).round().max(1.0),
            t: 0.0,
            pan: pan(at),
        });
    }

    pub fn add(&mut self, out: &mut [f32], pen: Pen) {
        let v = self.v;
        // A stopped stroke keeps its last pressure while it fades.
        let to = if self.stopped { self.pressure } else { pen.pressure };
        let k = ease(0.008, out.len() / 2, self.rate);
        self.speed += (pen.speed - self.speed) * k;
        self.pressure += (to - self.pressure) * k;
        let step = self.speed * 1000.0 / self.rate;
        let s = clamp01(self.speed / FULL_SPEED);
        let bed_amp = v.bed[0] * s.sqrt() * (0.35 + 0.65 * self.pressure);
        let body_amp = v.body[0] * s * (0.2 + 0.8 * self.pressure);
        let tooth = v.tooth_px / (1.0 + 0.6 * v.rough + 1.5 * pen.dry);
        let norm = 1.0 / (1.0 - v.width).hypot(v.width);
        let fade = 1.0 - ease(0.03, 1, self.rate);
        for frame in out.as_chunks_mut::<2>().0 {
            self.dist += step;
            while self.dist >= self.next_catch {
                self.dist -= self.next_catch;
                // Exponential gaps: real tooth is irregular.
                self.next_catch = tooth * (0.05 - (1.0 - self.rng.unit() * 0.999).ln());
                self.spawn(pen.dry);
            }
            let w = self.rng.white();
            let pink = self.pink[0].next(w);
            let mut lr = [0.0; 2];
            if bed_amp > 1e-5 {
                lr[0] = self.bed[0].run(pink) * bed_amp;
                lr[1] = if v.width > 0.0 {
                    let u = self.rng.white();
                    let other = self.pink[1].next(u);
                    self.bed[1].run((pink * (1.0 - v.width) + other * v.width) * norm) * bed_amp
                } else {
                    lr[0]
                };
            }
            if body_amp > 1e-5 {
                let b = self.body.run(w) * body_amp;
                lr = lr.map(|x| x + b);
            }
            let rng = &mut self.rng;
            self.grains.retain_mut(|g| {
                let y = g.filter.run(rng.white() * g.env * (g.t / g.attack).min(1.0));
                lr[0] += y * g.pan[0];
                lr[1] += y * g.pan[1];
                g.t += 1.0;
                if g.t >= g.attack {
                    g.env *= g.decay;
                }
                g.env >= 1e-4
            });
            if self.stopped {
                self.out *= fade;
            }
            for (o, x) in frame.iter_mut().zip(lr) {
                *o += soft_clip(x * v.gain) * self.out;
            }
        }
    }
}

/// The paper's tooth as a level around 1: a gentle rumble with sparse sharp
/// bumps where the point catches a fibre. Its mean is 1, so more grain never
/// makes the sound louder.
pub fn crackle(n: usize, rate: f32, rng: &mut Rng) -> Vec<f32> {
    let (mut slow, mut bump) = (1.0f32, 0.0f32);
    let (decay, smooth) = (1.0 - ease(0.003, 1, rate), ease(0.02, 1, rate));
    let mut out: Vec<f32> = (0..n)
        .map(|_| {
            slow += (0.6 + rng.unit() * 0.8 - slow) * smooth;
            if rng.unit() < 180.0 / rate {
                bump = 0.8 + rng.unit() * 1.2;
            }
            bump *= decay;
            slow + bump
        })
        .collect();
    let mean = out.iter().map(|v| f64::from(*v)).sum::<f64>() / n.max(1) as f64;
    out.iter_mut().for_each(|v| *v = (f64::from(*v) / mean) as f32);
    out
}

/// Filtered noise chopped by the paper's grain.
pub struct Noise {
    v: FamilyVoice,
    rate: f32,
    rng: Rng,
    filters: [Biquad; 2],
    crackle: Vec<f32>,
    at: f32,
    out: f32,
    bright: f32,
    grain: f32,
    step: f32,
    stopped: bool,
}

impl Noise {
    pub fn new(v: FamilyVoice, rate: f32, seed: u32) -> Self {
        let mut rng = Rng::new(seed);
        // Half a second: chopped at a changing rate, its loop is not heard.
        let crackle = if v.grain > 0.0 { crackle((rate / 2.0) as usize, rate, &mut rng) } else { vec![1.0] };
        Self {
            rate,
            filters: v.filters.map(|(k, hz, q)| Biquad::new(k, hz, q, rate)),
            crackle,
            at: 0.0,
            out: 0.0,
            bright: 1.0,
            grain: v.grain,
            step: v.grain_rate,
            stopped: false,
            rng,
            v,
        }
    }

    pub fn stop(&mut self) {
        self.stopped = true;
    }

    pub fn silent(&self) -> bool {
        self.stopped && self.out < SILENT
    }

    pub fn add(&mut self, out: &mut [f32], pen: Pen) {
        let n = out.len() / 2;
        let l = voice_level(&self.v, pen.speed, pen.pressure, pen.dry);
        let gain = if self.stopped { 0.0 } else { l.gain };
        let slow = ease(0.05, n, self.rate);
        self.bright += (l.bright - self.bright) * slow;
        self.grain += (l.grain - self.grain) * slow;
        let step = (self.v.grain_rate * (0.4 + 0.6 * clamp01(pen.speed / FULL_SPEED))).max(0.3);
        self.step += (step - self.step) * slow;
        for (f, (k, hz, q)) in self.filters.iter_mut().zip(self.v.filters) {
            f.tune(k, (hz * self.bright).min(16_000.0), q, self.rate);
        }
        // It follows the pen fast, goes quiet once the pen rests, and fades
        // more gently when it lifts.
        let fade = match gain {
            _ if self.stopped => 0.04,
            0.0 => 0.02,
            _ => 0.012,
        };
        let k = ease(fade, 1, self.rate);
        let len = self.crackle.len() as f32;
        for frame in out.as_chunks_mut::<2>().0 {
            self.out += (gain - self.out) * k;
            self.at = (self.at + self.step) % len;
            let chop = 1.0 - self.grain + self.grain * self.crackle.get(self.at as usize).copied().unwrap_or(1.0);
            let mut x = self.rng.white();
            for f in &mut self.filters {
                x = f.run(x);
            }
            let y = soft_clip(x * chop * self.out);
            frame.iter_mut().for_each(|o| *o += y);
        }
    }
}

const MAX_RASP: usize = 12;
/// Slice length range (ms), slices at once, playback rate slow and fast, its
/// random change, stereo spread, loudness exponent on speed, gain.
const SLICE_MS: [f32; 2] = [50.0, 120.0];
const OVERLAP: f32 = 3.0;
const RATE: [f32; 2] = [0.9, 1.12];
const RATE_JITTER: f32 = 0.08;
const SPREAD: f32 = 0.8;
const SPEED_CURVE: f32 = 0.6;
const GAIN: f32 = 8.0;

struct Slice {
    pos: f64,
    step: f64,
    len: f32,
    t: f32,
    pan: [f32; 2],
}

/// The pencil, played from a recording: overlapping windowed slices from
/// random places in it, so it never loops audibly.
pub struct Rasp {
    bank: Vec<f32>,
    /// Bank samples per output sample.
    ratio: f32,
    rate: f32,
    rng: Rng,
    slices: Vec<Slice>,
    env: f32,
    pressure: f32,
    wait: f32,
}

impl Rasp {
    pub fn new(bank: Vec<f32>, bank_rate: f32, rate: f32, seed: u32) -> Self {
        let slices = Vec::with_capacity(MAX_RASP);
        Self { bank, ratio: bank_rate / rate, rate, rng: Rng::new(seed), slices, env: 0.0, pressure: 0.5, wait: 0.0 }
    }

    fn spawn(&mut self, s: f32) -> f32 {
        let r = &mut self.rng;
        let len = (r.between(SLICE_MS) / 1000.0 * self.rate).round().max(64.0);
        let step = (RATE[0] + (RATE[1] - RATE[0]) * s) * (1.0 + (r.unit() - 0.5) * RATE_JITTER) * self.ratio;
        let room = self.bank.len() as f64 - f64::from(len * step) - 6.0;
        if room > 0.0 {
            if self.slices.len() >= MAX_RASP {
                self.slices.swap_remove(0);
            }
            let (pos, at) = (f64::from(r.unit()) * room, r.white() * SPREAD);
            self.slices.push(Slice { pos, step: f64::from(step), len, t: 0.0, pan: pan(at) });
        }
        len
    }

    pub fn add(&mut self, out: &mut [f32], pen: Pen) {
        self.pressure += (pen.pressure - self.pressure) * 0.2;
        let s = clamp01(pen.speed / FULL_SPEED);
        let target = if pen.speed > 0.01 { GAIN * s.powf(SPEED_CURVE) * (0.35 + 0.65 * self.pressure) } else { 0.0 };
        if target == 0.0 && self.env < 1e-5 {
            self.slices.clear();
            return;
        }
        let (attack, release) = (ease(0.008, 1, self.rate), ease(0.045, 1, self.rate));
        // A stroke starts with slices already part-way in, not one fading up
        // over half its length, which made the pencil late (v0.267.0).
        if target > 0.0 && self.slices.is_empty() {
            for k in 1..=OVERLAP as usize {
                self.spawn(s);
                if let Some(g) = self.slices.last_mut() {
                    g.t = (g.len * k as f32 / (OVERLAP + 1.0)).round();
                }
            }
            self.wait = 0.0;
        }
        // The slices add in power, and their windows' mean power is 0.375.
        let norm = 1.0 / (0.375 * OVERLAP).sqrt();
        for frame in out.as_chunks_mut::<2>().0 {
            self.env += (target - self.env) * if target > self.env { attack } else { release };
            if target > 0.0 {
                self.wait -= 1.0;
                if self.wait <= 0.0 {
                    let len = self.spawn(s);
                    self.wait = len / OVERLAP * (0.6 + 0.8 * self.rng.unit());
                }
            }
            let bank = &self.bank;
            let mut lr = [0.0; 2];
            self.slices.retain_mut(|g| {
                let w = 0.5 - 0.5 * (std::f32::consts::TAU * g.t / g.len).cos();
                let (j, f) = (g.pos as usize, g.pos.fract() as f32);
                let at = |i: usize| bank.get(i).copied().unwrap_or(0.0);
                let x = (at(j) * (1.0 - f) + at(j + 1) * f) * w;
                lr[0] += x * g.pan[0];
                lr[1] += x * g.pan[1];
                g.pos += g.step;
                g.t += 1.0;
                g.t < g.len
            });
            for (o, x) in frame.iter_mut().zip(lr) {
                *o += soft_clip(x * self.env * norm);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_crackle_averages_one() {
        let d = crackle(48_000, 48_000.0, &mut Rng::new(9));
        let mean = d.iter().sum::<f32>() / d.len() as f32;
        assert!((mean - 1.0).abs() < 1e-3 && d.iter().any(|v| *v > 1.5), "{mean}");
    }
}
