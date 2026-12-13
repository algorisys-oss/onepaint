//! Sharp zoom (spec 66 V8): once the view has rested for
//! [`SETTLE_MS`](onepaint_engine::sharp::SETTLE_MS) zoomed in past 1.25
//! device px per document px, the visible region is composited again at
//! screen resolution on a worker, with text and vector layers redrawn at
//! that scale, and the canvas shows it over the composite. An edit drops
//! the stage until the next one is ready; a pan or zoom keeps it (it is
//! still right where it reaches) until its successor arrives.

use onepaint_engine::Session;
use onepaint_engine::sharp::{MIN_SCALE, SETTLE_MS, Stage};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// The view a stage is for: document rect and scale, rounded so a still
/// view gives the same key every frame.
type Key = [i64; 5];

fn key(view: [f64; 4], scale: f64) -> Key {
    [view[0].floor() as i64, view[1].floor() as i64, view[2].ceil() as i64, view[3].ceil() as i64, (scale * 1000.0).round() as i64]
}

/// What to send the GPU this frame: `Some(Some(stage))` shows one,
/// `Some(None)` stops.
pub type SharpUpload = Option<Option<Arc<Stage>>>;

#[derive(Default)]
pub struct SharpView {
    /// Bumped by every change to the composite.
    revision: u64,
    /// The view this frame wants, and when it last changed (s).
    wanted: Option<Key>,
    since: f64,
    /// The stage on screen, and the view it was built for.
    shown: Option<(u64, Key)>,
    /// A job in flight.
    pending: Option<(u64, Key, Receiver<Stage>)>,
    /// The last view asked about with no stage to show (nothing sharp in
    /// view, or a stack that can't be enlarged): not asked again.
    declined: Option<(u64, Key)>,
}

impl SharpView {
    /// The composite changed.
    pub fn dirty(&mut self) {
        self.revision += 1;
    }

    /// One frame: `view` is the visible document rect (x, y, w, h), `scale`
    /// device px per document px, `max_px` the largest stage. Returns what
    /// the GPU should show, and asks for the repaints the wait needs.
    pub fn frame(&mut self, session: &Session, view: [f64; 4], scale: f64, max_px: u64, now: f64, ctx: &egui::Context) -> SharpUpload {
        let mut upload = None;
        if self.shown.is_some_and(|(rev, _)| rev != self.revision) {
            self.shown = None;
            upload = Some(None);
        }
        if !scale.is_finite() || scale <= MIN_SCALE {
            self.wanted = None;
            self.pending = None;
            if self.shown.take().is_some() {
                upload = Some(None);
            }
            return upload;
        }
        let k = key(view, scale);
        if self.wanted != Some(k) {
            self.wanted = Some(k);
            self.since = now;
        }
        if let Some((rev, pk, rx)) = &self.pending {
            match rx.try_recv() {
                Ok(stage) => {
                    if *rev == self.revision {
                        self.shown = Some((*rev, *pk));
                        upload = Some(Some(Arc::new(stage)));
                    }
                    self.pending = None;
                }
                Err(TryRecvError::Disconnected) => self.pending = None,
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(16));
                    return upload;
                }
            }
        }
        let current = |s: Option<(u64, Key)>| s == Some((self.revision, k));
        if current(self.shown) || current(self.declined) || session.is_stroking() {
            return upload;
        }
        let rest = now - self.since;
        if rest * 1000.0 < SETTLE_MS {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64((SETTLE_MS / 1000.0 - rest).max(0.0) + 0.01));
            return upload;
        }
        let Some(job) = session.sharp_job(view, scale, max_px) else {
            self.declined = Some((self.revision, k));
            if self.shown.take().is_some() {
                upload = Some(None);
            }
            return upload;
        };
        let (tx, rx) = channel();
        let repaint = ctx.clone();
        rayon::spawn(move || {
            let _ = tx.send(job.run());
            repaint.request_repaint();
        });
        self.pending = Some((self.revision, k, rx));
        upload
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_still_view_keeps_its_key() {
        assert_eq!(key([10.2, 5.9, 100.4, 49.2], 2.0), key([10.7, 5.1, 100.9, 49.6], 2.0));
        assert_ne!(key([10.0, 5.0, 100.0, 50.0], 2.0), key([10.0, 5.0, 100.0, 50.0], 2.5));
    }
}
