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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// UTC, ISO 8601.
    pub t: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// The app version it happened on.
    pub v: String,
}

/// The kinds of event logged.
pub mod kind {
    pub const GPU_LOST: &str = "gpu-lost";
    pub const SAVE_FAILED: &str = "save-failed";
    pub const AUTOSAVE_FAILED: &str = "autosave-failed";
    pub const MEMORY_OVER_BUDGET: &str = "memory-over-budget";
    pub const PANIC: &str = "panic";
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

/// Add `e` to `list`, keeping the newest [`MAX`]. Detail is cut to 300
/// characters.
pub fn push(list: &mut Vec<Entry>, mut e: Entry) {
    if let Some(d) = &mut e.detail {
        *d = d.chars().take(300).collect();
    }
    list.push(e);
    let over = list.len().saturating_sub(MAX);
    list.drain(..over);
}

fn entry(kind: &str, detail: Option<&str>) -> Entry {
    Entry { t: now_iso(), kind: kind.to_string(), detail: detail.map(str::to_string), v: env!("CARGO_PKG_VERSION").to_string() }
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
pub fn report(sys: &System, error: Option<&str>, log: &[Entry], now: &str) -> String {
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
    l.push(String::new());
    l.push(format!("Health log ({}):", log.len()));
    for h in log {
        let detail = h.detail.as_deref().map(|d| format!(" — {d}")).unwrap_or_default();
        l.push(format!("  {} v{} {}{detail}", h.t, h.v, h.kind));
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
    report(&sys, None, &app.health.entries(), &now_iso())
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

    #[test]
    fn the_report_names_the_machine_and_lists_the_log() {
        let sys = System {
            window: [1400.0, 900.0],
            pixels_per_point: 2.0,
            gpu: Some("Test GPU (Vulkan, DiscreteGpu)".into()),
            max_texture: Some(8192),
            compose_on_gpu: true,
        };
        let log =
            vec![Entry { t: "2026-12-12T01:02:03Z".into(), kind: kind::GPU_LOST.into(), detail: Some("Lost".into()), v: "1.2.3".into() }];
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
