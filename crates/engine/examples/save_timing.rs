//! How long saving a real drawing takes: the first save, one with nothing
//! changed, and one after a brush stroke.
//! `cargo run --release -p onepaint-engine --example save_timing -- FILE`
use onepaint_engine::{Command, Session};
use onepaint_stroke::StrokePoint;
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os().nth(1).ok_or("usage: save_timing FILE")?;
    let t = Instant::now();
    let mut s = Session::from_document(onepaint_formats::read_happypaint(&std::fs::read(path)?)?);
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1e3;
    println!("open: {:.0} ms, {} x {}, {} threads", ms(t), s.doc().width, s.doc().height, rayon::current_num_threads());
    let save = |what: &str, s: &mut Session| -> Result<(), Box<dyn std::error::Error>> {
        let t = Instant::now();
        let job = s.prepare_save();
        let ui = ms(t);
        let n = job.run()?.len();
        println!("{what}: {:.0} ms, {ui:.1} of them on the editing thread ({:.1} MB)", ms(t), n as f64 / 1e6);
        Ok(())
    };
    save("first save", &mut s)?;
    save("nothing changed", &mut s)?;
    save("nothing changed", &mut s)?;
    s.execute(Command::AddLayer)?;
    save("empty layer added", &mut s)?;
    let (w, h) = (f64::from(s.doc().width), f64::from(s.doc().height));
    s.stroke_begin(StrokePoint::at(w * 0.4, h * 0.4, 0.8, 0.0));
    let pts: Vec<_> = (1..60).map(|i| StrokePoint::at(w * 0.4 + f64::from(i) * 5.0, h * 0.4, 0.8, f64::from(i) * 8.0)).collect();
    s.stroke_extend(&pts);
    s.stroke_end();
    save("after a stroke", &mut s)?;
    Ok(())
}
