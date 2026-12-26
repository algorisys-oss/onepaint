//! The pencil's recording: "Pencil on Paper" by Sahand11 (CC0; see
//! THIRD_PARTY_NOTICES.md), cut by happypaint into a bank of pure rasp.

use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error;
use symphonia::core::formats::{TrackType, probe::Hint};
use symphonia::core::io::MediaSourceStream;

const MP3: &[u8] = include_bytes!("../assets/pencil-rasp.mp3");

/// Its first channel and sample rate; `None` if it can't be read.
pub fn decode() -> Option<(Vec<f32>, f32)> {
    let source = MediaSourceStream::new(Box::new(std::io::Cursor::new(MP3)), Default::default());
    let mut hint = Hint::new();
    hint.with_extension("mp3");
    let mut format = symphonia::default::get_probe().probe(&hint, source, Default::default(), Default::default()).ok()?;
    let track = format.default_track(TrackType::Audio)?;
    let params = track.codec_params.as_ref()?.audio()?;
    let mut decoder = symphonia::default::get_codecs().make_audio_decoder(params, &AudioDecoderOptions::default()).ok()?;
    let (mut bank, mut rate, mut part) = (Vec::new(), 0.0, Vec::new());
    while let Ok(Some(packet)) = format.next_packet() {
        match decoder.decode(&packet) {
            Ok(audio) => {
                rate = audio.spec().rate() as f32;
                part.resize(audio.samples_interleaved(), 0.0f32);
                audio.copy_to_slice_interleaved(&mut part);
                bank.extend(part.iter().step_by(audio.spec().channels().count().max(1)));
            }
            Err(Error::DecodeError(_)) => {}
            Err(_) => break,
        }
    }
    (rate > 0.0 && !bank.is_empty()).then_some((bank, rate))
}

#[cfg(test)]
mod tests {
    use onepaint_sound::{Family, Pen, Synth};

    /// 18.5 s of rasp, and the pencil plays from it.
    #[test]
    fn the_recording_decodes_and_plays() {
        let (bank, rate) = super::decode().unwrap();
        let secs = bank.len() as f32 / rate;
        assert!((17.0..20.0).contains(&secs), "{secs} s at {rate}");
        let rms = (bank.iter().map(|x| x * x).sum::<f32>() / bank.len() as f32).sqrt();
        assert!(rms > 0.005 && bank.iter().all(|x| x.abs() <= 1.5), "{rms}");
        let mut s = Synth::new(48_000.0, 1, 1.0, Some((bank, rate)));
        s.begin(Family::Pencil, 0.6);
        s.update(Pen { speed: 1.2, pressure: 0.6, dry: 0.0 });
        let mut out = vec![0.0; 4800];
        s.render(&mut out);
        assert!(out.iter().any(|x| x.abs() > 0.02));
    }
}
