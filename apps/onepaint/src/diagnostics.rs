//! Diagnostics (happypaint v0.241.13, `utils/diagnostics.ts`): what a user
//! can paste to us when something goes wrong.
//!
//! Two parts:
//! - a small health log of events that explain failures later (the GPU
//!   lost, a failed save or auto-save, memory over budget, a crash), kept in
//!   `health.json` beside the settings, 40 entries at most;
//! - [`report`]: version, OS, window, the GPU and its limits, an optional
//!   error, and the health log, as plain text.
//!
//! Nothing here sends anything anywhere: the user copies the report and
//! chooses to share it. No drawing content and no document names go in.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Entries kept.
pub const MAX: usize = 40;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// UTC, ISO 8601.
    pub t: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// The app version it happened on.
    pub v: String,
    /// Repeats merged into this entry (happypaint v0.253.1): how many in
    /// all, and the time of the last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub n: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<String>,
    /// The first GPU loss of a run: kept when the log is trimmed, so a burst
    /// of failures after it cannot push the cause out.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub first: bool,
}

/// The kinds of event logged.
pub mod kind {
    pub const GPU_LOST: &str = "gpu-lost";
    pub const SAVE_FAILED: &str = "save-failed";
    pub const AUTOSAVE_FAILED: &str = "autosave-failed";
    pub const MEMORY_OVER_BUDGET: &str = "memory-over-budget";
    pub const PANIC: &str = "panic";
    /// A frame of 300 ms or more while the window showed (`crate::stall`).
    pub const STALL: &str = "stall";
}

/// How far back a repeat is looked for (failures alternate kinds).
const MERGE_BACK: usize = 4;
/// Most pinned first-loss entries kept.
const MAX_PINNED: usize = 3;

/// The detail with its changing counters taken out, to spot a repeat
/// (`sameKey`): the exact ms of a stall, a loss's trail of steps.
fn same_key(e: &Entry) -> String {
    let mut d = e.detail.clone().unwrap_or_default();
    if let Some(i) = d.find(" · steps: ") {
        d.truncate(i);
    }
    // "(123 ms)": the bucket before it says enough.
    let mut out = String::with_capacity(d.len());
    let mut rest = d.as_str();
    while let Some(i) = rest.find('(') {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 1..];
        match tail.find(" ms)") {
            Some(j) if j > 0 && tail[..j].bytes().all(|b| b.is_ascii_digit()) => rest = &tail[j + 4..],
            _ => {
                out.push('(');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    format!("{}|{}|{out}", e.v, e.kind)
}

/// Add `e` to `list` (`withEvent`, happypaint v0.253.1): a repeat of one of
/// the last few entries bumps its count instead of adding a line; trimming
/// to `max` keeps the pinned entries and the newest.
pub fn with_event(list: &mut Vec<Entry>, e: Entry, max: usize) {
    let key = same_key(&e);
    let from = list.len().saturating_sub(MERGE_BACK);
    if let Some(hit) = list[from..].iter_mut().rev().find(|x| !x.first && same_key(x) == key) {
        hit.n = Some(hit.n.unwrap_or(1) + 1);
        hit.last = Some(e.t);
        return;
    }
    list.push(e);
    if list.len() <= max {
        return;
    }
    let pinned: Vec<usize> = list.iter().enumerate().filter(|(_, x)| x.first).map(|(i, _)| i).collect();
    let pinned = &pinned[pinned.len().saturating_sub(MAX_PINNED)..];
    let rest: Vec<usize> = list.iter().enumerate().filter(|(_, x)| !x.first).map(|(i, _)| i).collect();
    let rest = &rest[rest.len().saturating_sub(max - pinned.len())..];
    let mut i = 0;
    list.retain(|_| {
        let keep = pinned.contains(&i) || rest.contains(&i);
        i += 1;
        keep
    });
}

pub fn default_path() -> Option<PathBuf> {
    crate::settings::default_path().map(|p| p.with_file_name("health.json"))
}

/// `secs` since the Unix epoch as `YYYY-MM-DDTHH:MM:SSZ` (Howard Hinnant's
/// civil-from-days).
pub fn iso_utc(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

fn now_iso() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    iso_utc(secs)
}

fn read(path: &Path) -> Vec<Entry> {
    std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Add `e` to `list`: repeats merge, the first GPU loss stays, and at most
/// [`MAX`] lines are kept. Detail is cut to 300 characters.
pub fn push(list: &mut Vec<Entry>, mut e: Entry) {
    if let Some(d) = &mut e.detail {
        *d = d.chars().take(300).collect();
    }
    with_event(list, e, MAX);
}

static LOSS_SEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn entry(kind: &str, detail: Option<&str>) -> Entry {
    // The first GPU loss of a run is pinned (happypaint v0.253.1).
    let first = kind == kind::GPU_LOST && !LOSS_SEEN.swap(true, std::sync::atomic::Ordering::Relaxed);
    Entry {
        t: now_iso(),
        kind: kind.to_string(),
        detail: detail.map(str::to_string),
        v: env!("CARGO_PKG_VERSION").to_string(),
        first,
        ..Default::default()
    }
}

/// Append to the log file at `path` (best-effort; the panic hook uses it).
pub fn append(path: &Path, kind: &str, detail: Option<&str>) {
    let mut list = read(path);
    push(&mut list, entry(kind, detail));
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(json) = serde_json::to_vec(&list) {
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

/// The health log: in memory, and in `path` when there is one.
#[derive(Default)]
pub struct Health {
    path: Option<PathBuf>,
    mem: Vec<Entry>,
}

impl Health {
    pub fn load(path: Option<PathBuf>) -> Self {
        Self { path, mem: Vec::new() }
    }

    /// Note an event. Never pass drawing content or document names.
    pub fn log(&mut self, kind: &str, detail: Option<&str>) {
        log::warn!("health: {kind} {}", detail.unwrap_or(""));
        match &self.path {
            Some(p) => append(p, kind, detail),
            None => push(&mut self.mem, entry(kind, detail)),
        }
    }

    /// Oldest first.
    pub fn entries(&self) -> Vec<Entry> {
        match &self.path {
            Some(p) => read(p),
            None => self.mem.clone(),
        }
    }

    pub fn clear(&mut self) {
        self.mem.clear();
        if let Some(p) = &self.path {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// Record panics in the health log before the default hook prints them.
pub fn install_panic_hook() {
    let Some(path) = default_path() else { return };
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let at = info.location().map(|l| format!(" at {}:{}", l.file(), l.line())).unwrap_or_default();
        let msg = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned());
        append(&path, kind::PANIC, Some(&format!("{}{at}", msg.unwrap_or_default())));
        prev(info);
    }));
}

/// What the report says about the machine and the window.
#[derive(Clone, Debug, Default)]
pub struct System {
    pub window: [f32; 2],
    pub pixels_per_point: f32,
    /// The adapter (name, backend, type, driver), when there is a GPU.
    pub gpu: Option<String>,
    pub max_texture: Option<u32>,
    /// Where the canvas composites.
    pub compose_on_gpu: bool,
}

/// The plain-text report (no drawing content, no document names).
#[cfg(test)]
pub fn report(sys: &System, error: Option<&str>, log: &[Entry], now: &str) -> String {
    report_with(sys, error, log, now, None)
}

/// [`report`] with the session's stalls.
pub fn report_with(sys: &System, error: Option<&str>, log: &[Entry], now: &str, stalls: Option<&str>) -> String {
    let mut l = vec![
        format!("onepaint {} — diagnostic report {now}", env!("CARGO_PKG_VERSION")),
        format!("OS: {} {} ({})", std::env::consts::OS, std::env::consts::ARCH, std::env::consts::FAMILY),
        format!("Window: {:.0}×{:.0} @{}x", sys.window[0], sys.window[1], sys.pixels_per_point),
    ];
    match &sys.gpu {
        Some(g) => {
            l.push(format!("GPU: {g}"));
            if let Some(m) = sys.max_texture {
                l.push(format!("Max texture: {m}"));
            }
            l.push(format!("Compositing on the {}", if sys.compose_on_gpu { "GPU" } else { "CPU" }));
        }
        None => l.push("GPU: unavailable (CPU canvas)".into()),
    }
    if let Some(e) = error {
        l.push(String::new());
        l.push(format!("Error: {e}"));
    }
    if let Some(s) = stalls {
        l.push(s.to_string());
    }
    l.push(String::new());
    l.push(format!("Health log ({}):", log.len()));
    for h in log {
        let detail = h.detail.as_deref().map(|d| format!(" — {d}")).unwrap_or_default();
        let times = match (h.n, &h.last) {
            (Some(n), Some(last)) if n > 1 => format!(" (×{n}, last {last})"),
            _ => String::new(),
        };
        l.push(format!("  {} v{} {}{detail}{times}", h.t, h.v, h.kind));
    }
    l.join("\n")
}

/// [`report`] for the running app.
pub fn app_report(app: &crate::App, ctx: &egui::Context) -> String {
    let r = ctx.content_rect();
    let sys = System {
        window: [r.width(), r.height()],
        pixels_per_point: ctx.pixels_per_point(),
        gpu: app.gpu_info.as_ref().map(|g| g.0.clone()),
        max_texture: app.gpu_info.as_ref().map(|g| g.1),
        compose_on_gpu: app.gpu_compose,
    };
    let stalls = crate::stall::summary_line(&app.stalls.summary());
    report_with(&sys, None, &app.health.entries(), &now_iso(), Some(&stalls))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_dates() {
        assert_eq!(iso_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_utc(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(iso_utc(1_797_033_600 + 3_723), "2026-12-12T01:02:03Z");
    }

    #[test]
    fn the_log_keeps_the_newest_forty_and_trims_detail() {
        let mut h = Health::load(None);
        for i in 0..45 {
            h.log(kind::SAVE_FAILED, Some(&format!("{i} {}", "x".repeat(400))));
        }
        let e = h.entries();
        assert_eq!(e.len(), MAX);
        assert!(e[0].detail.as_deref().is_some_and(|d| d.starts_with("5 ")));
        assert_eq!(e[0].detail.as_deref().map(|d| d.chars().count()), Some(300));
    }

    // happypaint `diagnostics.test.ts` withEvent (v0.253.1).
    fn ev(i: usize, kind: &str, detail: &str, first: bool) -> Entry {
        Entry { t: format!("t{i}"), kind: kind.into(), v: "1".into(), detail: Some(detail.into()), first, ..Default::default() }
    }

    #[test]
    fn a_repeat_of_a_recent_entry_bumps_its_count_alternating_kinds_too() {
        let mut log = Vec::new();
        for i in 0..20 {
            with_event(&mut log, ev(2 * i, "graphics-unavailable", "GraphicsLostError", false), MAX);
            with_event(&mut log, ev(2 * i + 1, kind::GPU_LOST, &format!("1600×1200 · steps: frame {i}"), false), MAX);
        }
        assert_eq!(log.len(), 2);
        assert_eq!((log[0].n, log[1].n), (Some(20), Some(20)));
        assert_eq!(log[1].last.as_deref(), Some("t39"));
    }

    #[test]
    fn a_different_detail_is_a_new_line() {
        let mut log = vec![ev(0, kind::GPU_LOST, "1600×1200", false)];
        with_event(&mut log, ev(1, kind::GPU_LOST, "4000×3000", false), MAX);
        assert_eq!(log.len(), 2);
    }

    #[test]
    fn trimming_keeps_the_pinned_first_loss() {
        let mut log = vec![ev(0, kind::GPU_LOST, "the cause", true)];
        for i in 1..=60 {
            with_event(&mut log, ev(i, kind::SAVE_FAILED, &format!("distinct {i}"), false), 40);
        }
        assert_eq!(log.len(), 40);
        assert_eq!(log[0].detail.as_deref(), Some("the cause"));
        assert_eq!(log[39].detail.as_deref(), Some("distinct 60"));
    }

    #[test]
    fn the_first_loss_is_never_merged_into() {
        let mut log = vec![ev(0, kind::GPU_LOST, "a", true)];
        with_event(&mut log, ev(1, kind::GPU_LOST, "a", false), MAX);
        assert_eq!(log.len(), 2);
        assert_eq!(log[0].n, None);
    }

    #[test]
    fn a_merged_line_says_how_many_in_the_report() {
        let mut log = Vec::new();
        for i in 0..3 {
            with_event(&mut log, ev(i, kind::AUTOSAVE_FAILED, "disk full", false), MAX);
        }
        let r = report(&System::default(), None, &log, "now");
        assert!(r.contains("autosave-failed — disk full (×3, last t2)"), "{r}");
    }

    #[test]
    fn the_report_names_the_machine_and_lists_the_log() {
        let sys = System {
            window: [1400.0, 900.0],
            pixels_per_point: 2.0,
            gpu: Some("Test GPU (Vulkan, DiscreteGpu)".into()),
            max_texture: Some(8192),
            compose_on_gpu: true,
        };
        let log = vec![Entry {
            t: "2026-12-12T01:02:03Z".into(),
            kind: kind::GPU_LOST.into(),
            detail: Some("Lost".into()),
            v: "1.2.3".into(),
            ..Default::default()
        }];
        let r = report(&sys, Some("boom"), &log, "2026-12-12T02:00:00Z");
        assert!(r.starts_with(&format!("onepaint {} — diagnostic report 2026-12-12T02:00:00Z", env!("CARGO_PKG_VERSION"))));
        for want in [
            "Window: 1400×900 @2x",
            "GPU: Test GPU (Vulkan, DiscreteGpu)",
            "Max texture: 8192",
            "Error: boom",
            "Health log (1):",
            "  2026-12-12T01:02:03Z v1.2.3 gpu-lost — Lost",
        ] {
            assert!(r.contains(want), "{want:?} in\n{r}");
        }
        let cpu = report(&System::default(), None, &[], "t");
        assert!(cpu.contains("GPU: unavailable") && !cpu.contains("Error:"));
    }
}
