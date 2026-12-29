//! Drawing sounds (happypaint v0.256.1 and v0.256.2, `audio/drawing-sounds.ts`
//! and `scratch-worklet.js`): the scratch of a pencil, the rasp of charcoal,
//! a nib on paper, a felt marker's squeak and an airbrush's hiss.
//!
//! Pure: [`Synth::render`] fills stereo blocks from the stroke's speed
//! (screen px per ms, so zoom does not change the sound), its pressure and
//! how dry a dip-ink nib is. The app owns the audio device. Nothing here
//! allocates once a synth is made, bar a voice's first grains.

mod dsp;
mod voices;

pub use voices::{Noise, Rasp, Scratch};

/// The real tool a brush sounds like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Pencil,
    Charcoal,
    Ink,
    Marker,
    Airbrush,
}

impl Family {
    pub const ALL: [Family; 5] = [Family::Pencil, Family::Charcoal, Family::Ink, Family::Marker, Family::Airbrush];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterKind {
    Highpass,
    Bandpass,
    Lowpass,
}

/// A filtered-noise voice: markers and airbrushes.
#[derive(Clone, Copy, Debug)]
pub struct FamilyVoice {
    pub filters: [(FilterKind, f32, f32); 2],
    /// Loudness at full speed and pressure, before the master volume.
    pub gain: f32,
    /// How much the paper's grain chops the sound (0 smooth, 1 crackly).
    pub grain: f32,
    /// Crackle playback rate at full speed.
    pub grain_rate: f32,
    /// How much speed drives loudness (0, the airbrush: pressure only).
    pub speed_sens: f32,
    /// How far the filters brighten at full speed.
    pub brighten: f32,
}

pub fn family_voice(f: Family) -> FamilyVoice {
    use FilterKind::{Bandpass, Highpass, Lowpass};
    let v = |filters, gain, grain, grain_rate, speed_sens, brighten| FamilyVoice { filters, gain, grain, grain_rate, speed_sens, brighten };
    match f {
        Family::Pencil => v([(Highpass, 1800.0, 0.7), (Bandpass, 4200.0, 0.9)], 0.55, 0.55, 1.6, 1.0, 0.35),
        Family::Charcoal => v([(Highpass, 600.0, 0.7), (Bandpass, 2000.0, 0.6)], 0.7, 0.8, 1.1, 1.0, 0.3),
        Family::Ink => v([(Highpass, 3500.0, 0.7), (Bandpass, 6500.0, 1.8)], 0.4, 0.35, 2.2, 1.0, 0.25),
        Family::Marker => v([(Bandpass, 1100.0, 1.4), (Lowpass, 2600.0, 0.7)], 0.5, 0.15, 0.8, 1.0, 0.2),
        Family::Airbrush => v([(Highpass, 4500.0, 0.7), (Lowpass, 12000.0, 0.7)], 0.22, 0.0, 1.0, 0.0, 0.0),
    }
}

/// A point catching on the paper's tooth: grains spawned by distance over a
/// sliding bed of pink noise and a low body.
#[derive(Clone, Copy, Debug)]
pub struct ScratchVoice {
    /// Mean screen px between catches.
    pub tooth_px: f32,
    /// 0 smooth, 1 very rough paper.
    pub rough: f32,
    /// Grain pitch range, Hz, and its filter's Q.
    pub grain_hz: [f32; 2],
    pub grain_q: f32,
    /// Grain length range, ms.
    pub grain_ms: [f32; 2],
    /// The bed's level, pitch and Q.
    pub bed: [f32; 3],
    /// The body's level and pitch.
    pub body: [f32; 2],
    /// Stereo spread of the grains, and width of the bed (0..1).
    pub spread: f32,
    pub width: f32,
    pub gain: f32,
}

pub fn scratch_voice(f: Family) -> Option<ScratchVoice> {
    Some(match f {
        Family::Pencil => ScratchVoice {
            tooth_px: 0.8,
            rough: 0.85,
            grain_hz: [1300.0, 2600.0],
            grain_q: 1.6,
            grain_ms: [0.8, 2.5],
            bed: [1.0, 9800.0, 1.4],
            body: [0.0, 900.0],
            spread: 0.6,
            width: 0.7,
            gain: 4.4,
        },
        Family::Charcoal => ScratchVoice {
            tooth_px: 1.6,
            rough: 1.0,
            grain_hz: [900.0, 3800.0],
            grain_q: 1.5,
            grain_ms: [2.5, 8.0],
            bed: [0.5, 1600.0, 0.6],
            body: [0.35, 300.0],
            spread: 0.4,
            width: 0.0,
            gain: 2.6,
        },
        Family::Ink => ScratchVoice {
            tooth_px: 3.5,
            rough: 0.3,
            grain_hz: [3800.0, 7500.0],
            grain_q: 4.0,
            grain_ms: [0.6, 1.8],
            bed: [0.12, 6000.0, 1.5],
            body: [0.08, 600.0],
            spread: 0.2,
            width: 0.0,
            gain: 3.4,
        },
        Family::Marker | Family::Airbrush => return None,
    })
}

/// Screen speed, px/ms, that counts as full speed.
pub const FULL_SPEED: f32 = 1.6;
/// How long a stroke keeps sounding after its last move, seconds. Moves come
/// every frame (about 17 ms, 33 if one is dropped); much longer and the
/// sound outlasts the hand (happypaint v0.267.0).
const HOLD: f32 = 0.045;
/// Time constant of the speed smoothing, ms.
const SPEED_TAU: f64 = 15.0;

pub(crate) fn clamp01(v: f32) -> f32 {
    if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Level {
    pub gain: f32,
    pub bright: f32,
    pub grain: f32,
}

/// How loud, bright and grainy a voice is at this speed and pressure; `dry`
/// 0..1 is a dip-ink nib running out.
pub fn voice_level(v: &FamilyVoice, speed: f32, pressure: f32, dry: f32) -> Level {
    let (s, d) = (clamp01(speed / FULL_SPEED), clamp01(dry));
    // Rises fast as a movement starts, then levels off.
    let motion = if v.speed_sens > 0.0 { s.sqrt() * v.speed_sens + (1.0 - v.speed_sens) } else { 1.0 };
    Level {
        gain: v.gain * motion * (0.35 + 0.65 * clamp01(pressure)) * (1.0 + 0.5 * d),
        bright: 1.0 + v.brighten * (s - 0.5),
        grain: (v.grain + (1.0 - v.grain) * 0.8 * d).min(1.0),
    }
}

/// Master gain for a volume slider, 0..1 (perceptual: squared).
pub fn master_gain(volume: f32) -> f32 {
    clamp01(volume).powi(2) * 0.8
}

/// What the pen is doing now, for the voices.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pen {
    /// Screen px per ms, smoothed ([`SpeedMeter`]).
    pub speed: f32,
    pub pressure: f32,
    pub dry: f32,
}

/// Screen speed from pointer positions, low-passed: raw speed flutters. The
/// weight follows the time between moves, so a 120 Hz pen and a 60 Hz mouse
/// follow the hand equally fast.
#[derive(Clone, Copy, Debug, Default)]
pub struct SpeedMeter {
    last: Option<([f32; 2], f64)>,
    speed: f32,
}

impl SpeedMeter {
    /// The pen is at `p` (screen px) at `ms`.
    pub fn add(&mut self, p: [f32; 2], ms: f64) -> f32 {
        if let Some((q, t)) = self.last
            && ms > t
        {
            let raw = (p[0] - q[0]).hypot(p[1] - q[1]) / (ms - t) as f32;
            self.speed += (raw.min(FULL_SPEED * 3.0) - self.speed) * (1.0 - (-(ms - t) / SPEED_TAU).exp()) as f32;
        }
        self.last = Some((p, ms));
        self.speed
    }
}

enum Voice {
    Scratch(Box<Scratch>),
    Noise(Box<Noise>),
    /// The recorded pencil, which every pencil stroke shares.
    Rasp,
}

/// Every drawing sound of the app: one stroke at a time, with the last
/// stroke fading out under the next.
pub struct Synth {
    rate: f32,
    seed: u32,
    rasp: Option<Rasp>,
    now: Option<Voice>,
    /// Ended strokes, still fading.
    tails: Vec<Voice>,
    pen: Pen,
    /// Samples left before a pen that sent no more moves counts as still.
    hold: usize,
    master: f32,
    target: f32,
}

const BLOCK: usize = 128;
const MAX_TAILS: usize = 4;

impl Synth {
    /// `recording`: the pencil's bank of rasp, mono at `bank_rate`; without
    /// one the pencil is synthesised.
    pub fn new(rate: f32, seed: u32, volume: f32, recording: Option<(Vec<f32>, f32)>) -> Self {
        let rasp = recording.map(|(bank, bank_rate)| Rasp::new(bank, bank_rate, rate, seed ^ 0x9e37_79b9));
        let g = master_gain(volume);
        Self {
            rate,
            seed: seed.max(1),
            rasp,
            now: None,
            tails: Vec::with_capacity(MAX_TAILS + 1),
            pen: Pen::default(),
            hold: 0,
            master: g,
            target: g,
        }
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.target = master_gain(volume);
    }

    /// A stroke starts.
    pub fn begin(&mut self, family: Family, pressure: f32) {
        self.end();
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223) | 1;
        self.pen = Pen { speed: 0.0, pressure: clamp01(pressure), dry: 0.0 };
        self.hold = 0;
        self.now = Some(match scratch_voice(family) {
            _ if family == Family::Pencil && self.rasp.is_some() => Voice::Rasp,
            Some(v) => Voice::Scratch(Box::new(Scratch::new(v, self.rate, self.seed))),
            None => Voice::Noise(Box::new(Noise::new(family_voice(family), self.rate, self.seed))),
        });
    }

    /// The pen moved.
    pub fn update(&mut self, pen: Pen) {
        self.pen = Pen { speed: if pen.speed.is_finite() { pen.speed.clamp(0.0, 10.0) } else { 0.0 }, ..pen };
        self.hold = (HOLD * self.rate) as usize;
    }

    /// The stroke ended: it fades out.
    pub fn end(&mut self) {
        match self.now.take() {
            None | Some(Voice::Rasp) => {}
            Some(mut v) => {
                match &mut v {
                    Voice::Scratch(s) => s.stop(),
                    Voice::Noise(n) => n.stop(),
                    Voice::Rasp => {}
                }
                if self.tails.len() == MAX_TAILS {
                    self.tails.remove(0);
                }
                self.tails.push(v);
            }
        }
    }

    pub fn playing(&self) -> bool {
        self.now.is_some()
    }

    /// Fill `out`, interleaved left and right.
    pub fn render(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        let ease = 1.0 - (-1.0 / (0.05 * self.rate)).exp();
        for block in out.chunks_mut(BLOCK * 2) {
            let pen = Pen { speed: if self.hold > 0 { self.pen.speed } else { 0.0 }, ..self.pen };
            self.hold = self.hold.saturating_sub(block.len() / 2);
            let rasping = matches!(self.now, Some(Voice::Rasp));
            match &mut self.now {
                Some(Voice::Scratch(s)) => s.add(block, pen),
                Some(Voice::Noise(n)) => n.add(block, pen),
                _ => {}
            }
            if let Some(r) = &mut self.rasp {
                r.add(block, if rasping { pen } else { Pen { speed: 0.0, ..pen } });
            }
            self.tails.retain_mut(|v| match v {
                Voice::Scratch(s) => {
                    s.add(block, Pen::default());
                    !s.silent()
                }
                Voice::Noise(n) => {
                    n.add(block, Pen::default());
                    !n.silent()
                }
                Voice::Rasp => false,
            });
            for s in block.chunks_mut(2) {
                self.master += (self.target - self.master) * ease;
                s.iter_mut().for_each(|x| *x *= self.master);
            }
        }
    }
}
