//! Stalls (happypaint v0.253.11, `utils/stall-monitor.ts`): notice when the
//! app stops responding, and say what was running at the time.
//!
//! happypaint keeps a 100 ms heartbeat and counts a tick 300 ms late or
//! more as a stall. egui repaints only when something changes, so a gap
//! between frames here is idle, not stuck. Instead each frame's own time
//! (`IntegrationInfo::cpu_usage`: the app's UI and the render, without the
//! vsync wait) is measured: a frame of 300 ms or more is a stall. A frame
//! that opened a native file dialog (they block until the user answers),
//! the first frames after launch, and a minimised window don't count.

use std::collections::BTreeSet;

/// A frame this long or longer (ms) is a stall.
pub const MIN_STALL_MS: f64 = 300.0;
/// Frames after launch that never count (fonts, shaders, the first upload).
const WARM_UP_FRAMES: u64 = 30;

thread_local! {
    static DIALOG: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A native file dialog, marked so the frame that waits for it is not taken
/// for a stall. Use this instead of `crate::stall::file_dialog()`.
pub fn file_dialog() -> rfd::FileDialog {
    DIALOG.with(|d| d.set(true));
    rfd::FileDialog::new()
}

/// What the monitor knows: the work running at the last frame's start, the
/// count and the worst stall.
#[derive(Debug, Default)]
pub struct StallMonitor {
    frames: u64,
    prev: BTreeSet<String>,
    count: u32,
    worst_ms: f64,
    worst_tags: Vec<String>,
}

/// Stalls seen this session.
#[derive(Clone, Debug, PartialEq)]
pub struct Summary {
    pub count: u32,
    pub worst_ms: f64,
    pub worst_tags: Vec<String>,
}

impl StallMonitor {
    /// The start of a frame: `last_ms` is the previous frame's time (`None`
    /// on the first), `running` the work running now. Returns the stall to
    /// log, as its length and the work running at the start of the stalled
    /// frame or now (sorted), when there was one.
    pub fn frame(&mut self, last_ms: Option<f64>, running: BTreeSet<String>, visible: bool) -> Option<(f64, Vec<String>)> {
        self.frames += 1;
        let dialog = DIALOG.with(|d| d.replace(false));
        let tags: Vec<String> = self.prev.union(&running).cloned().collect();
        self.prev = running;
        let ms = last_ms?;
        if ms < MIN_STALL_MS || !visible || dialog || self.frames <= WARM_UP_FRAMES {
            return None;
        }
        self.count += 1;
        if ms > self.worst_ms {
            self.worst_ms = ms;
            self.worst_tags = tags.clone();
        }
        Some((ms, tags))
    }

    pub fn summary(&self) -> Summary {
        Summary { count: self.count, worst_ms: self.worst_ms, worst_tags: self.worst_tags.clone() }
    }
}

/// A stall's health-log detail (`stallDetail`). The bucket and the work,
/// not the exact ms, decide which stalls merge into one counted line.
pub fn stall_detail(ms: f64, tags: &[String], context: Option<&str>) -> String {
    let bucket = if ms >= 3000.0 {
        "≥3 s"
    } else if ms >= 1000.0 {
        "1–3 s"
    } else {
        "0.3–1 s"
    };
    let during = if tags.is_empty() { "nothing tagged".to_string() } else { tags.join(", ") };
    let context = context.map(|c| format!(" · {c}")).unwrap_or_default();
    format!("{bucket} ({} ms) · during: {during}{context}", ms.round())
}

/// The report's line about stalls.
pub fn summary_line(s: &Summary) -> String {
    if s.count == 0 {
        "Stalls this session: none".into()
    } else {
        let during = if s.worst_tags.is_empty() { "nothing tagged".to_string() } else { s.worst_tags.join(", ") };
        format!("Stalls this session: {} · worst {} ms during {during}", s.count, s.worst_ms.round())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostics::{Entry, with_event};

    fn set(tags: &[&str]) -> BTreeSet<String> {
        tags.iter().map(|s| s.to_string()).collect()
    }

    /// A monitor past its warm-up.
    fn warm() -> StallMonitor {
        let mut m = StallMonitor::default();
        for _ in 0..WARM_UP_FRAMES {
            m.frame(Some(16.0), set(&[]), true);
        }
        m
    }

    #[test]
    fn quick_frames_report_nothing_and_a_slow_one_reports_how_slow() {
        let mut m = warm();
        assert_eq!(m.frame(Some(16.0), set(&[]), true), None);
        assert_eq!(m.frame(Some(299.0), set(&[]), true), None);
        assert_eq!(m.frame(Some(800.0), set(&[]), true), Some((800.0, vec![])));
    }

    #[test]
    fn names_the_work_running_at_the_frames_start_or_now() {
        let mut m = warm();
        m.frame(Some(16.0), set(&["stroke"]), true);
        // The stroke ended inside the slow frame; a save is running now.
        assert_eq!(m.frame(Some(700.0), set(&["save"]), true), Some((700.0, vec!["save".into(), "stroke".into()])));
        // Earlier work does not carry over.
        assert_eq!(m.frame(Some(700.0), set(&[]), true), Some((700.0, vec!["save".into()])));
    }

    #[test]
    fn a_hidden_window_a_dialog_and_the_warm_up_are_not_stalls() {
        let mut m = StallMonitor::default();
        assert_eq!(m.frame(Some(2000.0), set(&[]), true), None, "warming up");
        let mut m = warm();
        assert_eq!(m.frame(Some(30_000.0), set(&[]), false), None);
        let _ = file_dialog();
        assert_eq!(m.frame(Some(9000.0), set(&[]), true), None, "waiting on a file dialog");
        assert!(m.frame(Some(900.0), set(&[]), true).is_some(), "the mark lasts one frame");
    }

    #[test]
    fn summary_keeps_the_count_and_the_worst_stall() {
        let mut m = warm();
        m.frame(Some(16.0), set(&["save"]), true);
        m.frame(Some(400.0), set(&["save"]), true);
        m.frame(Some(2000.0), set(&["save"]), true);
        m.frame(Some(700.0), set(&[]), true);
        assert_eq!(m.summary(), Summary { count: 3, worst_ms: 2000.0, worst_tags: vec!["save".into()] });
        assert_eq!(summary_line(&m.summary()), "Stalls this session: 3 · worst 2000 ms during save");
        assert_eq!(summary_line(&StallMonitor::default().summary()), "Stalls this session: none");
    }

    #[test]
    fn stalls_in_the_same_bucket_with_the_same_work_merge_into_one_counted_line() {
        let e = |detail: String| Entry {
            t: "2026-12-23T00:00:00Z".into(),
            kind: "stall".into(),
            detail: Some(detail),
            v: "0.1.2".into(),
            ..Default::default()
        };
        let both = vec!["save".to_string(), "stroke".to_string()];
        let mut log = Vec::new();
        for (ms, tags) in [(420.0, both.clone()), (910.0, both.clone()), (1500.0, both), (450.0, vec!["stroke-end".to_string()])] {
            with_event(&mut log, e(stall_detail(ms, &tags, None)), 40);
        }
        assert_eq!(log.len(), 3);
        assert_eq!(log[0].n, Some(2));
        assert_eq!(log[0].detail.as_deref(), Some("0.3–1 s (420 ms) · during: save, stroke"));
        assert_eq!(log[1].detail.as_deref(), Some("1–3 s (1500 ms) · during: save, stroke"));
    }

    #[test]
    fn the_detail_carries_the_drawing_context_when_given() {
        assert_eq!(
            stall_detail(3200.0, &[], Some("1600×1200 · 16-bit-float · 3 layers")),
            "≥3 s (3200 ms) · during: nothing tagged · 1600×1200 · 16-bit-float · 3 layers"
        );
    }
}
