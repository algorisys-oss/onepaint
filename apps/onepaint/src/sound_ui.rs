//! Drawing sounds (happypaint v0.256.1, v0.256.2): the sound of the real tool
//! while you draw. This file follows the stroke and holds the setting; the
//! sound itself is made in `onepaint-sound` and played by [`output`], which
//! only builds with the `sound` feature (Linux needs ALSA's headers for it).

use onepaint_engine::Tool;
use onepaint_sound::{Family, Pen, SpeedMeter};
use serde::{Deserialize, Serialize};

use crate::App;

/// Whether this build can play sounds at all; the setting hides without it.
pub const AVAILABLE: bool = cfg!(any(feature = "sound", test));

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub on: bool,
    /// 0..1.
    pub volume: f32,
}

impl Default for Prefs {
    fn default() -> Self {
        Self { on: false, volume: 0.6 }
    }
}

impl Prefs {
    pub fn coerced(self) -> Self {
        let volume = if self.volume.is_finite() { self.volume.clamp(0.0, 1.0) } else { Self::default().volume };
        Self { volume, ..self }
    }
}

/// The sound a brush makes: only those whose real tool makes one. Digital
/// brushes, paint and watercolour stay silent.
pub fn family_of(id: &str) -> Option<Family> {
    match id {
        // A digital round, not a pencil; a soft brush, not a nib.
        "hard-round" | "sumi-e" => return None,
        "manga-g-pen" | "manga-maru-pen" | "manga-kabura-pen" | "manga-school-pen" | "manga-millipen" => return Some(Family::Ink),
        "marker" | "chisel-marker" | "twist-calligraphy" => return Some(Family::Marker),
        _ => {}
    }
    match onepaint_brush::preset(id)?.category.as_str() {
        "Sketching" => Some(Family::Pencil),
        "Charcoal & Chalk" => Some(Family::Charcoal),
        "Ink" => Some(Family::Ink),
        "Airbrush" => Some(Family::Airbrush),
        _ => None,
    }
}

/// What the player is told.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Volume(f32),
    Begin(Family, f32),
    Move(Pen),
    End,
}

/// The stroke being followed, and the player.
#[derive(Default)]
pub struct State {
    /// `Some` while a stroke that sounds is down.
    meter: Option<SpeedMeter>,
    /// A stroke is down, sounding or not.
    down: bool,
    last: Option<egui::Pos2>,
    volume: f32,
    /// What was sent, for the tests: they open no audio device.
    #[cfg(test)]
    pub sent: Vec<Event>,
    #[cfg(all(feature = "sound", not(test)))]
    player: Option<output::Player>,
}

impl State {
    #[cfg(test)]
    fn send(&mut self, e: Event) {
        self.sent.push(e);
    }

    #[cfg(all(feature = "sound", not(test)))]
    fn send(&mut self, e: Event) {
        // The device went away (headphones pulled out): the next stroke
        // opens whatever is the default then.
        if matches!(e, Event::Begin(..)) && self.player.as_ref().is_some_and(output::Player::lost) {
            self.player = None;
            self.warm(self.volume);
        }
        if let Some(p) = &self.player {
            p.send(e);
        }
    }

    #[cfg(not(any(feature = "sound", test)))]
    fn send(&mut self, _: Event) {}

    /// Open the device ahead of the first stroke.
    fn warm(&mut self, _volume: f32) {
        #[cfg(all(feature = "sound", not(test)))]
        if self.player.is_none() {
            self.player = Some(output::Player::open(_volume));
        }
    }

    fn close(&mut self) {
        self.meter = None;
        #[cfg(all(feature = "sound", not(test)))]
        {
            self.player = None;
        }
    }
}

/// After the canvas took this frame's input: follow its stroke.
pub fn after_canvas(app: &mut App, now_ms: f64) {
    let prefs = app.settings.drawing_sounds;
    // A stroke that snapped to a shape is being resized, not drawn.
    let stroke = app.canvas.sounding_stroke().filter(|_| app.session.tool() == Tool::Brush);
    let s = &mut app.sound;
    if !prefs.on || !AVAILABLE {
        if s.meter.is_some() {
            s.send(Event::End);
        }
        s.down = stroke.is_some();
        s.close();
        return;
    }
    s.warm(prefs.volume);
    if s.volume != prefs.volume {
        s.volume = prefs.volume;
        s.send(Event::Volume(prefs.volume));
    }
    let Some((at, pressure)) = stroke else {
        s.down = false;
        if s.meter.take().is_some() {
            s.send(Event::End);
        }
        return;
    };
    if !s.down {
        s.down = true;
        if let Some(f) = family_of(&app.session.current_brush().id) {
            let mut m = SpeedMeter::default();
            m.add([at.x, at.y], now_ms);
            (s.meter, s.last) = (Some(m), Some(at));
            s.send(Event::Begin(f, pressure));
        }
    } else if let Some(m) = &mut s.meter
        && s.last != Some(at)
    {
        // A nib scratches as the last two fifths of its ink go.
        let dry = app.session.ink_left().map_or(0.0, |left| (1.0 - left / 0.4).clamp(0.0, 1.0) as f32);
        let speed = m.add([at.x, at.y], now_ms);
        s.last = Some(at);
        s.send(Event::Move(Pen { speed, pressure, dry }));
    }
}

#[cfg(all(feature = "sound", not(test)))]
mod output {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{Receiver, Sender, channel};

    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{ErrorKind, FromSample, SampleFormat, SizedSample};
    use onepaint_sound::Synth;

    use super::Event;

    /// The open device. Dropping it closes the device.
    pub struct Player {
        events: Sender<Event>,
        lost: Arc<AtomicBool>,
        /// Dropped with the player, which ends the thread.
        _alive: Sender<()>,
    }

    impl Player {
        /// Decodes the recording and opens the device on a thread of its
        /// own, which then holds the stream: neither may hold up drawing,
        /// and a stream can't change threads on every platform.
        pub fn open(volume: f32) -> Self {
            let (events, rx) = channel();
            let (alive, gone) = channel::<()>();
            let lost = Arc::new(AtomicBool::new(false));
            let flag = lost.clone();
            let run = move || match stream(volume, rx, flag.clone()) {
                Ok(_stream) => {
                    // Returns once the player is dropped.
                    let _ = gone.recv();
                }
                Err(e) => {
                    log::warn!("drawing sounds: {e}");
                    flag.store(true, Ordering::Relaxed);
                }
            };
            if let Err(e) = std::thread::Builder::new().name("sound".into()).spawn(run) {
                log::warn!("drawing sounds: {e}");
                lost.store(true, Ordering::Relaxed);
            }
            Self { events, lost, _alive: alive }
        }

        pub fn send(&self, e: Event) {
            // No receiver: the device failed, which `lost` says.
            let _ = self.events.send(e);
        }

        pub fn lost(&self) -> bool {
            self.lost.load(Ordering::Relaxed)
        }
    }

    fn stream(volume: f32, rx: Receiver<Event>, lost: Arc<AtomicBool>) -> Result<cpal::Stream, cpal::Error> {
        let device = cpal::default_host().default_output_device().ok_or(ErrorKind::DeviceNotAvailable)?;
        let config = device.default_output_config()?;
        let bank = crate::pencil_rasp::decode();
        if bank.is_none() {
            log::warn!("drawing sounds: the pencil recording did not decode; it is synthesised instead");
        }
        let synth = Synth::new(config.sample_rate() as f32, 0x5eed, volume, bank);
        let format = config.sample_format();
        let stream = match format {
            SampleFormat::F32 => build::<f32>(&device, config.into(), synth, rx, lost),
            SampleFormat::I16 => build::<i16>(&device, config.into(), synth, rx, lost),
            SampleFormat::I32 => build::<i32>(&device, config.into(), synth, rx, lost),
            SampleFormat::U16 => build::<u16>(&device, config.into(), synth, rx, lost),
            SampleFormat::U8 => build::<u8>(&device, config.into(), synth, rx, lost),
            SampleFormat::F64 => build::<f64>(&device, config.into(), synth, rx, lost),
            _ => Err(ErrorKind::UnsupportedConfig.into()),
        }?;
        stream.play()?;
        Ok(stream)
    }

    fn build<T: SizedSample + FromSample<f32>>(
        device: &cpal::Device,
        config: cpal::StreamConfig,
        mut synth: Synth,
        rx: Receiver<Event>,
        lost: Arc<AtomicBool>,
    ) -> Result<cpal::Stream, cpal::Error> {
        let channels = usize::from(config.channels).max(1);
        let mut buf = [0.0f32; 512];
        let fill = move |out: &mut [T], _: &cpal::OutputCallbackInfo| {
            for e in rx.try_iter() {
                match e {
                    Event::Volume(v) => synth.set_volume(v),
                    Event::Begin(f, p) => synth.begin(f, p),
                    Event::Move(p) => synth.update(p),
                    Event::End => synth.end(),
                }
            }
            for part in out.chunks_mut(buf.len() / 2 * channels) {
                let stereo = &mut buf[..part.len() / channels * 2];
                synth.render(stereo);
                for (frame, lr) in part.chunks_mut(channels).zip(stereo.as_chunks::<2>().0) {
                    for (c, o) in frame.iter_mut().enumerate() {
                        // Mono hears both sides; past stereo stays silent.
                        *o = T::from_sample(match c {
                            _ if channels == 1 => (lr[0] + lr[1]) / 2.0,
                            0 | 1 => lr[c],
                            _ => 0.0,
                        });
                    }
                }
            }
        };
        let failed = move |e: cpal::Error| match e.kind() {
            ErrorKind::DeviceChanged | ErrorKind::Xrun | ErrorKind::RealtimeDenied => log::debug!("drawing sounds: {e}"),
            _ => {
                log::warn!("drawing sounds: {e}");
                lost.store(true, Ordering::Relaxed);
            }
        };
        device.build_output_stream(config, fill, failed, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_brushes_whose_real_tool_sounds_have_one() {
        for (id, f) in [
            ("pencil", Family::Pencil),
            ("graphite", Family::Pencil),
            ("charcoal", Family::Charcoal),
            ("soft-pastel", Family::Charcoal),
            ("crowquill", Family::Ink),
            ("manga-g-pen", Family::Ink),
            ("marker", Family::Marker),
            ("soft-airbrush", Family::Airbrush),
        ] {
            assert!(onepaint_brush::preset(id).is_some(), "{id}");
            assert_eq!(family_of(id), Some(f), "{id}");
        }
        for id in ["hard-round", "sumi-e", "watercolor", "oil-paint", "screentone", "flatting", "glow", "no-such-brush"] {
            assert_eq!(family_of(id), None, "{id}");
        }
    }

    #[test]
    fn the_setting_is_off_by_default_and_coerced() {
        assert!(!Prefs::default().on);
        assert_eq!(Prefs { on: true, volume: 7.0 }.coerced().volume, 1.0);
        assert_eq!(Prefs { on: true, volume: f32::NAN }.coerced().volume, 0.6);
    }
}
