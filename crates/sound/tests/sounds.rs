//! Ported from happypaint `drawing-sounds.test.ts`, plus what its browser
//! test measures at the output.

use onepaint_sound::*;

const RATE: f32 = 48_000.0;

/// Loudness of `ms` of sound, moving at `speed` (`None`: no more moves).
fn play(s: &mut Synth, ms: usize, speed: Option<f32>, pressure: f32, dry: f32) -> f32 {
    let (mut sum, mut n) = (0.0f64, 0);
    let mut buf = [0.0f32; 48 * 8 * 2];
    for _ in 0..ms / 8 {
        if let Some(speed) = speed {
            s.update(Pen { speed, pressure, dry });
        }
        s.render(&mut buf);
        assert!(buf.iter().all(|x| x.is_finite() && x.abs() <= 1.0));
        sum += buf.iter().map(|x| f64::from(x * x)).sum::<f64>();
        n += buf.len();
    }
    (sum / n as f64).sqrt() as f32
}

fn bank() -> (Vec<f32>, f32) {
    let mut x = 7u32;
    let noise = (0..44_100).map(|_| {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (x >> 16) as f32 / 327_680.0 - 0.1
    });
    (noise.collect(), 44_100.0)
}

fn stroke(f: Family, speed: f32, pressure: f32, dry: f32) -> f32 {
    let mut s = Synth::new(RATE, 3, 1.0, Some(bank()));
    s.begin(f, pressure);
    play(&mut s, 400, Some(speed), pressure, dry)
}

#[test]
fn levels_follow_speed_pressure_and_a_dry_nib() {
    let v = family_voice(Family::Pencil);
    let g = |s, p, d| voice_level(&v, s, p, d).gain;
    assert!(g(FULL_SPEED, 0.5, 0.0) > g(FULL_SPEED / 4.0, 0.5, 0.0) && g(FULL_SPEED, 1.0, 0.0) > g(FULL_SPEED, 0.2, 0.0));
    assert_eq!(g(0.0, 1.0, 0.0), 0.0);
    assert!(voice_level(&family_voice(Family::Airbrush), 0.0, 1.0, 0.0).gain > 0.0);
    let ink = family_voice(Family::Ink);
    let (dry, wet) = (voice_level(&ink, 1.0, 0.5, 1.0), voice_level(&ink, 1.0, 0.5, 0.0));
    assert!(dry.gain > wet.gain && dry.grain > wet.grain);
    assert_eq!((master_gain(0.0), master_gain(f32::NAN)), (0.0, 0.0));
    assert!(master_gain(0.5) < master_gain(1.0) / 2.0);
}

#[test]
fn every_family_sounds_and_a_faster_harder_stroke_is_louder() {
    for f in Family::ALL {
        let full = stroke(f, FULL_SPEED, 0.9, 0.0);
        assert!(full > 0.003, "{f:?} {full}");
        assert!(full > stroke(f, FULL_SPEED, 0.1, 0.0) * 1.2, "{f:?} pressure");
        if f != Family::Airbrush {
            assert!(full > stroke(f, 0.15, 0.9, 0.0) * 1.3, "{f:?} speed");
        }
    }
    assert!(stroke(Family::Ink, 1.0, 0.5, 1.0) > stroke(Family::Ink, 1.0, 0.5, 0.0) * 1.2, "a dry nib scratches harder");
}

#[test]
fn a_still_pen_falls_silent_and_the_airbrush_hisses_on() {
    for f in Family::ALL {
        let mut s = Synth::new(RATE, 5, 1.0, Some(bank()));
        s.begin(f, 0.8);
        let moving = play(&mut s, 300, Some(1.2), 0.8, 0.0);
        play(&mut s, 500, None, 0.8, 0.0);
        let still = play(&mut s, 200, None, 0.8, 0.0);
        if f == Family::Airbrush {
            assert!(still > moving * 0.7, "{still} of {moving}");
        } else {
            assert!(still < moving * 0.01, "{f:?}: {still} of {moving}");
        }
        s.update(Pen { speed: 1.2, pressure: 0.8, dry: 0.0 });
        s.end();
        assert!(!s.playing());
        play(&mut s, 600, None, 0.8, 0.0);
        assert!(play(&mut s, 200, None, 0.8, 0.0) < 1e-5, "{f:?} after the lift");
    }
}

#[test]
fn the_pencil_sounds_with_no_recording_and_volume_zero_is_silent() {
    let mut s = Synth::new(RATE, 3, 1.0, None);
    s.begin(Family::Pencil, 0.5);
    assert!(play(&mut s, 300, Some(1.0), 0.5, 0.0) > 0.003);
    s.set_volume(0.0);
    play(&mut s, 600, Some(1.0), 0.5, 0.0);
    assert!(play(&mut s, 100, Some(1.0), 0.5, 0.0) < 1e-4);
}

#[test]
fn speed_is_smoothed_and_survives_repeated_times() {
    let mut m = SpeedMeter::default();
    assert_eq!(m.add([0.0, 0.0], 0.0), 0.0);
    let first = m.add([8.0, 0.0], 8.0);
    assert!((first - 0.4134).abs() < 1e-3);
    assert_eq!(m.add([90.0, 0.0], 8.0), first);
    for i in 2..60 {
        m.add([90.0 + 8.0 * i as f32, 0.0], 8.0 * f64::from(i));
    }
    assert!((m.add([90.0 + 480.0, 0.0], 480.0) - 1.0).abs() < 0.05);
}

#[test]
fn a_fast_pen_and_a_slow_mouse_follow_the_hand_equally_fast() {
    let after = |step: f64| {
        let mut m = SpeedMeter::default();
        let mut t = 0.0;
        while t <= 24.0 {
            m.add([t as f32, 0.0], t);
            t += step;
        }
        m.add([24.0, 0.0], 24.0)
    };
    assert!((after(4.0) - after(12.0)).abs() < 1e-3, "{} {}", after(4.0), after(12.0));
}

/// Milliseconds until a stroke is half as loud as it gets, and from the last
/// move until it is a tenth as loud; medians, since the sounds are noise.
fn timing(f: Family) -> (usize, usize) {
    let mut runs: Vec<(usize, usize)> = (1..=21)
        .map(|seed| {
            let mut s = Synth::new(RATE, seed * 977, 1.0, Some(bank()));
            s.begin(f, 0.7);
            let mut m = SpeedMeter::default();
            m.add([0.0, 0.0], 0.0);
            // 1 ms at a time, the pen moving every 8 ms for 400 ms.
            let rms: Vec<f32> = (0..700)
                .map(|ms| {
                    if ms % 8 == 0 && ms <= 400 {
                        let speed = m.add([ms as f32 * 1.2, 0.0], ms as f64);
                        s.update(Pen { speed, pressure: 0.7, dry: 0.0 });
                    }
                    let mut buf = [0.0f32; 96];
                    s.render(&mut buf);
                    buf.iter().map(|x| x * x).sum::<f32>()
                })
                .collect();
            let level = |at: usize| (rms[at.saturating_sub(7)..=at].iter().sum::<f32>() / 8.0).sqrt();
            let full = (rms[200..400].iter().sum::<f32>() / 200.0).sqrt();
            let start = (0..400).find(|&i| level(i) > full * 0.5).unwrap_or(400);
            let quiet = (400..700).find(|&i| level(i) < full * 0.1).unwrap_or(700) - 400;
            (start, quiet)
        })
        .collect();
    runs.sort_unstable_by_key(|r| r.0);
    let start = runs[10].0;
    runs.sort_unstable_by_key(|r| r.1);
    (start, runs[10].1)
}

#[test]
fn the_sound_starts_and_stops_with_the_pen() {
    // The airbrush hisses for as long as it is held.
    for f in [Family::Pencil, Family::Charcoal, Family::Ink, Family::Marker] {
        let (start, quiet) = timing(f);
        eprintln!("{f:?}: half loud after {start} ms, quiet after {quiet} ms");
        assert!(start <= 30, "{f:?} starts {start} ms late");
        assert!(quiet <= 115, "{f:?} goes on for {quiet} ms");
    }
}
