//! Help ▸ Licence…: activate onepaint with the purchase email and licence
//! key, see the licence's state, check it now, or remove it from this device
//! (happypaint `licence-dialog.tsx` and `licence-store.ts`, v0.213.0/v0.215.0).
//!
//! The record lives in the config dir (`licence.json`), next to this
//! install's seat id (`device-id`). After activation the licence works
//! offline; it is re-checked with the server about once a day while online
//! (the hourly tick here asks; `onepaint_licence` decides when it is due).
//! Server calls run on worker threads; their results arrive through `rx`.

use std::path::PathBuf;
use std::sync::mpsc;

use egui::{RichText, Ui};
use onepaint_licence::{self as lic, Client, LicenceRecord, LicenceStatus, Removal};
use onepaint_ui_kit::theme::{self, Tokens};
use onepaint_ui_kit::widgets;

use crate::App;
use crate::net::{self, HttpLicence};

/// How often the clock ticks for the countdown and the background re-check.
const TICK_SECS: f64 = 60.0 * 60.0;
/// The first background check waits this long after start.
const FIRST_TICK_SECS: f64 = 8.0;

enum Done {
    Online(bool),
    Activated(Result<LicenceRecord, String>),
    Rechecked(LicenceRecord),
    Removed(Removal),
    /// A job ended without a request (offline).
    Idle,
}

pub struct Licence {
    dir: Option<PathBuf>,
    record: Option<LicenceRecord>,
    device_id: String,
    email: String,
    key: String,
    /// Message from the last activation attempt, shown under the form.
    error: Option<String>,
    /// Shown once after Remove.
    notice: Option<String>,
    /// From the last probe; `None` until the first one answers.
    online: Option<bool>,
    /// A server request is in flight.
    busy: bool,
    probing: bool,
    tx: mpsc::Sender<Done>,
    rx: mpsc::Receiver<Done>,
    next_tick: f64,
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn config_dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("art", "onepaint", "onepaint").map(|d| d.config_dir().to_path_buf())
}

impl Licence {
    pub fn load() -> Self {
        Self::load_from(config_dir())
    }

    /// `dir: None` keeps everything in memory (tests, no home dir).
    pub fn load_from(dir: Option<PathBuf>) -> Self {
        let record =
            dir.as_ref().and_then(|d| std::fs::read_to_string(d.join("licence.json")).ok()).and_then(|t| LicenceRecord::from_json(&t));
        let device_id = dir.as_ref().map_or_else(|| uuid::Uuid::new_v4().to_string(), |d| device_id(d));
        let (tx, rx) = mpsc::channel();
        Self {
            dir,
            record,
            device_id,
            email: String::new(),
            key: String::new(),
            error: None,
            notice: None,
            online: None,
            busy: false,
            probing: false,
            tx,
            rx,
            next_tick: FIRST_TICK_SECS,
        }
    }

    pub fn status(&self) -> LicenceStatus {
        lic::licence_status(self.record.as_ref(), now_ms())
    }

    /// May premium features run? The single gate they should read. Nothing
    /// is gated yet.
    #[allow(dead_code)]
    pub fn is_premium(&self) -> bool {
        self.status().is_premium()
    }

    fn store(&mut self, rec: Option<LicenceRecord>) {
        self.record = rec;
        let Some(dir) = &self.dir else { return };
        let path = dir.join("licence.json");
        // Quota or a read-only dir: keep the in-memory state for the session.
        let _ = match &self.record {
            Some(r) => serde_json::to_vec_pretty(r)
                .map_err(std::io::Error::other)
                .and_then(|j| std::fs::create_dir_all(dir).and_then(|()| onepaint_formats::write_atomic(&path, &j))),
            None => std::fs::remove_file(&path).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) }),
        };
    }

    /// Ask whether a network is up, unless a probe is already out.
    pub fn probe(&mut self) {
        if self.probing {
            return;
        }
        self.probing = true;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Done::Online(net::probe_online()));
        });
    }

    /// Re-check with the server: when due, or now if `force`. Probes first,
    /// so nothing is sent while offline.
    pub fn recheck(&mut self, force: bool) {
        let Some(rec) = self.record.clone() else { return };
        if self.busy || !(force || lic::needs_recheck(Some(&rec), now_ms())) {
            return;
        }
        self.busy = true;
        let (tx, device) = (self.tx.clone(), self.device_id.clone());
        std::thread::spawn(move || {
            let online = net::probe_online();
            let _ = tx.send(Done::Online(online));
            let now = now_ms();
            if lic::should_recheck(Some(&rec), online, force, now) {
                let _ = tx.send(Done::Rechecked(lic::recheck(&Client::new(HttpLicence), &rec, &device, now)));
            } else {
                // Offline: no request went out, so the record stays as it is
                // (checked_at is for attempts).
                let _ = tx.send(Done::Idle);
            }
        });
    }

    fn activate(&mut self) {
        if self.busy {
            return;
        }
        match lic::check_form(&self.email, &self.key, self.online != Some(false)) {
            Err(m) => self.error = Some(m),
            Ok((email, key)) => {
                self.busy = true;
                self.error = None;
                let (tx, device) = (self.tx.clone(), self.device_id.clone());
                std::thread::spawn(move || {
                    let r = lic::activate(&Client::new(HttpLicence), &email, &key, &device, now_ms());
                    let _ = tx.send(Done::Activated(r));
                });
            }
        }
    }

    fn remove(&mut self) {
        if self.busy {
            return;
        }
        self.busy = true;
        let (tx, device, rec) = (self.tx.clone(), self.device_id.clone(), self.record.clone());
        std::thread::spawn(move || {
            let online = net::probe_online();
            let _ = tx.send(Done::Online(online));
            let _ = tx.send(Done::Removed(lic::release(&Client::new(HttpLicence), rec.as_ref(), &device, online)));
        });
    }

    /// Apply finished jobs; start the hourly check. Call once per frame.
    pub fn tick(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if now >= self.next_tick {
            self.next_tick = now + TICK_SECS;
            self.recheck(false);
        }
        while let Ok(done) = self.rx.try_recv() {
            match done {
                Done::Online(on) => {
                    self.online = Some(on);
                    self.probing = false;
                }
                Done::Activated(r) => {
                    self.busy = false;
                    match r {
                        Ok(rec) => {
                            self.store(Some(rec));
                            self.key.clear();
                            self.notice = None;
                        }
                        Err(m) => self.error = Some(m),
                    }
                }
                Done::Idle => self.busy = false,
                Done::Rechecked(rec) => {
                    self.busy = false;
                    // The record may have been removed or replaced meanwhile.
                    if self.record.as_ref().is_some_and(|r| r.key == rec.key) {
                        self.store(Some(rec));
                    }
                }
                Done::Removed(removal) => {
                    self.busy = false;
                    self.store(None);
                    self.error = None;
                    self.notice = Some(match removal {
                        Removal::Released => "The licence was removed from this device. You can activate it on another one.".into(),
                        Removal::KeptSeat => "The licence was removed from this device, but the licence server could not be reached, so this device still counts as one of your activations.".into(),
                    });
                }
            }
        }
        if self.busy || self.probing {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }
}

/// This install's seat id: made once, then read back.
fn device_id(dir: &std::path::Path) -> String {
    let path = dir.join("device-id");
    if let Ok(id) = std::fs::read_to_string(&path) {
        let id = id.trim();
        if !id.is_empty() {
            return id.to_string();
        }
    }
    let id = uuid::Uuid::new_v4().to_string();
    let _ = std::fs::create_dir_all(dir).and_then(|()| onepaint_formats::write_atomic(&path, id.as_bytes()));
    id
}

/// `YYYY-MM-DD` (UTC) for ms since the epoch.
pub fn date(ms: i64) -> String {
    // Howard Hinnant's civil_from_days.
    let z = ms.div_euclid(86_400_000) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// One line for the licence state (the dialog and the About line).
pub fn status_line(status: &LicenceStatus) -> String {
    match status {
        LicenceStatus::None => "Not activated".into(),
        LicenceStatus::Active { days_left } => {
            format!("Active. Works offline for {days_left} more day{}.", if *days_left == 1 { "" } else { "s" })
        }
        LicenceStatus::Lapsed => format!(
            "Paused: not confirmed with the licence server for {} days. Connect to the internet and press Check now.",
            lic::GRACE_DAYS
        ),
        LicenceStatus::Revoked { message } => {
            format!("Not valid: {}", message.as_deref().unwrap_or("the licence server no longer accepts this key."))
        }
    }
}

pub fn dialog(app: &mut App, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let l = &mut app.licence;
    ui.set_width(460.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Licence").font(theme::semibold(15.0)).color(t.fg));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let (text, color) = match l.online {
                Some(true) => ("Online", t.success),
                Some(false) => ("Offline", t.fg_faint),
                None => ("Checking…", t.fg_faint),
            };
            ui.label(RichText::new(text).color(t.fg_muted));
            let (rect, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
            ui.painter().circle_filled(rect.center(), 4.0, color);
        });
    });
    ui.label(RichText::new(concat!("onepaint ", env!("CARGO_PKG_VERSION"))).color(t.fg_faint));
    ui.add_space(8.0);
    let busy = l.busy;
    if let Some(rec) = l.record.clone() {
        let status = lic::licence_status(Some(&rec), now_ms());
        let color = match status {
            LicenceStatus::Active { .. } => t.success,
            LicenceStatus::Lapsed => t.warning,
            _ => t.danger,
        };
        ui.add(egui::Label::new(RichText::new(status_line(&status)).color(color)).wrap());
        ui.add_space(6.0);
        egui::Grid::new("licence-facts").num_columns(2).spacing([14.0, 4.0]).show(ui, |ui| {
            for (k, v) in [
                ("Email", rec.email.clone()),
                ("Key", lic::mask_key(&rec.key)),
                ("Activated", date(rec.activated_at())),
                ("Last confirmed", date(rec.validated_at)),
            ] {
                ui.label(RichText::new(k).color(t.fg_muted));
                ui.label(RichText::new(v).color(t.fg));
                ui.end_row();
            }
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!busy && l.online != Some(false), |ui| {
                if widgets::secondary_button(ui, if busy { "Checking…" } else { "Check now" }, 110.0).clicked() {
                    l.recheck(true);
                }
            });
            ui.add_enabled_ui(!busy, |ui| {
                if widgets::danger_button(ui, "Remove from this device", 170.0).clicked() {
                    l.remove();
                }
            });
        });
        ui.add_space(4.0);
        ui.add(
            egui::Label::new(RichText::new("Removing frees this activation, so you can use the key on another device.").color(t.fg_faint))
                .wrap(),
        );
        return;
    }
    if let Some(n) = &l.notice {
        ui.add(egui::Label::new(RichText::new(n).color(t.fg_muted)).wrap());
        ui.add_space(8.0);
    }
    ui.add(
        egui::Label::new(
            RichText::new(
                "Activate onepaint with the email address you bought it with and your licence key. Activation needs the internet; after that the licence also works offline.",
            )
            .color(t.fg_muted),
        )
        .wrap(),
    );
    ui.add_space(8.0);
    widgets::section_label(ui, "Email");
    let email = ui.add_enabled(!busy, egui::TextEdit::singleline(&mut l.email).desired_width(f32::INFINITY).hint_text("you@example.com"));
    widgets::section_label(ui, "Licence key");
    let key = ui.add_enabled(
        !busy,
        egui::TextEdit::singleline(&mut l.key).desired_width(f32::INFINITY).hint_text(lic::KEY_PLACEHOLDER).font(theme::mono(13.0)),
    );
    if key.changed() {
        // A pasted or typed key is tidied as it goes.
        l.key = lic::format_key(&l.key);
    }
    if email.changed() || key.changed() {
        l.error = None;
    }
    if let Some(e) = &l.error {
        ui.add_space(4.0);
        ui.add(egui::Label::new(RichText::new(e).color(t.danger)).wrap());
    }
    ui.add_space(10.0);
    let submit = (email.lost_focus() || key.lost_focus()) && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let offline = l.online == Some(false);
    ui.horizontal(|ui| {
        ui.add_enabled_ui(!busy && !offline, |ui| {
            if widgets::primary_button(ui, if busy { "Activating…" } else { "Activate" }, 110.0).clicked() || (submit && !busy && !offline)
            {
                l.activate();
            }
        });
        if offline {
            ui.label(RichText::new("Connect to the internet to activate.").color(t.fg_faint));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_utc_calendar_days() {
        assert_eq!(date(0), "1970-01-01");
        assert_eq!(date(951_782_400_000), "2000-02-29");
        assert_eq!(date(1_795_996_800_000), "2026-11-30");
        assert_eq!(date(1_795_996_800_000 - 1), "2026-11-29");
        assert_eq!(date(-86_400_000), "1969-12-31");
    }

    #[test]
    fn stored_record_and_device_id_survive_a_restart() {
        let dir = std::env::temp_dir().join(format!("onepaint-licence-test-{}", uuid::Uuid::new_v4()));
        let mut a = Licence::load_from(Some(dir.clone()));
        a.store(Some(LicenceRecord::new("me@example.com".into(), "OP-AB12-CD34-EF56-GH78".into(), now_ms())));
        let b = Licence::load_from(Some(dir.clone()));
        assert_eq!(b.record, a.record);
        assert_eq!(b.device_id, a.device_id);
        assert!(b.status().is_premium());
        let mut b = b;
        b.store(None);
        assert_eq!(Licence::load_from(Some(dir.clone())).record, None);
        std::fs::write(dir.join("licence.json"), "{not json").unwrap();
        assert_eq!(Licence::load_from(Some(dir.clone())).record, None, "a corrupt entry reads as no licence");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn status_lines() {
        assert_eq!(status_line(&LicenceStatus::Active { days_left: 1 }), "Active. Works offline for 1 more day.");
        assert!(status_line(&LicenceStatus::Lapsed).starts_with("Paused"));
        assert!(status_line(&LicenceStatus::Revoked { message: Some("Refunded".into()) }).contains("Refunded"));
    }
}
