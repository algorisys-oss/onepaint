//! The Navigator's picture (happypaint v0.217.0): the whole drawing small.
//! [`Session::navigator_job`] snapshots the document (tiles are shared
//! copy-on-write); [`NavJob::run`] composites and shrinks it on any thread.

use crate::Session;

/// A snapshot to composite into the Navigator's thumbnail.
pub struct NavJob {
    doc: onepaint_doc::Document,
}

/// Straight sRGB RGBA8 pixels, `size[0]` × `size[1]`.
pub struct NavPicture {
    pub size: [usize; 2],
    pub rgba: Vec<u8>,
}

impl Session {
    /// Snapshot the drawing for the Navigator.
    pub fn navigator_job(&self) -> NavJob {
        NavJob { doc: self.flatten_doc().into_owned() }
    }
}

impl NavJob {
    /// Composite and box-filter down to fit `max` (never upscaled). The box
    /// filter averages every source pixel, so a thin line in a big drawing
    /// still shows (happypaint reads back at up to 4× for the same reason).
    pub fn run(self, max: [usize; 2]) -> NavPicture {
        let (w, h) = (self.doc.width as usize, self.doc.height as usize);
        let mut flat = onepaint_compose::flatten(&self.doc, None);
        self.doc.space().convert(&mut flat, onepaint_color::Space::Linear);
        let scale = (max[0] as f64 / w as f64).min(max[1] as f64 / h as f64).min(1.0);
        let tw = ((w as f64 * scale).round() as usize).clamp(1, w.max(1));
        let th = ((h as f64 * scale).round() as usize).clamp(1, h.max(1));
        let mut rgba = Vec::with_capacity(tw * th * 4);
        for y in 0..th {
            let (y0, y1) = (y * h / th, ((y + 1) * h / th).max(y * h / th + 1).min(h));
            for x in 0..tw {
                let (x0, x1) = (x * w / tw, ((x + 1) * w / tw).max(x * w / tw + 1).min(w));
                let mut acc = [0.0f32; 4];
                for sy in y0..y1 {
                    for px in flat[(sy * w + x0) * 4..(sy * w + x1) * 4].as_chunks::<4>().0 {
                        for (a, v) in acc.iter_mut().zip(px) {
                            *a += v;
                        }
                    }
                }
                let n = ((y1 - y0) * (x1 - x0)) as f32;
                let [r, g, b, a] = acc.map(|v| v / n);
                // Premultiplied linear → straight sRGB.
                let un = |c: f32| if a > 0.0 { (c / a).clamp(0.0, 1.0) } else { 0.0 };
                let enc = |c: f32| (onepaint_color::linear_to_srgb(un(c)) * 255.0).round() as u8;
                rgba.extend_from_slice(&[enc(r), enc(g), enc(b), (a.clamp(0.0, 1.0) * 255.0).round() as u8]);
            }
        }
        NavPicture { size: [tw, th], rgba }
    }
}
