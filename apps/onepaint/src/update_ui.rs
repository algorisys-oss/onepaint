//! The update card (happypaint `desktop-update.tsx`, v0.214.0): about ten
//! seconds after start, and every six hours while the app stays open, read
//! the release feed. When a newer version exists, a card in the bottom-right
//! corner offers **Install and restart** or **Later**. Nothing installs
//! without that click.
//!
//! Install: download (with progress), check the signature, unpack next to
//! the app; then the unsaved-changes guard (`Pending::InstallUpdate`) asks to
//! save, and only then is the app swapped and restarted. If anything fails,
//! nothing is replaced.
//!
//! Debug builds never check on their own (Help ▸ Check for updates still
//! does). `ONEPAINT_UPDATE_FEED` points the check at another feed, for tests.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;

use egui::{Align2, RichText};
use onepaint_ui_kit::theme::{self, Tokens};
use onepaint_ui_kit::widgets;

use crate::App;
use crate::update::{self, Offer};

const FIRST_CHECK_SECS: f64 = 10.0;
const CHECK_EVERY_SECS: f64 = 6.0 * 60.0 * 60.0;
/// "You have the latest version" stays up this long.
const NOTE_SECS: f64 = 4.0;

enum Done {
    Checked { manual: bool, result: Result<Option<Offer>, String> },
    Staged(Result<(PathBuf, PathBuf), String>),
}

#[derive(Clone, Debug, PartialEq)]
enum Phase {
    Idle,
    Checking {
        manual: bool,
    },
    Available(Offer),
    Downloading(Offer),
    /// Unpacked next to the app and waiting for the unsaved-changes guard.
    Ready {
        offer: Offer,
        staged: PathBuf,
        target: PathBuf,
    },
    /// A message the card shows until dismissed (or for a moment).
    Note {
        text: String,
        until: Option<f64>,
        error: bool,
    },
}

pub struct Updater {
    phase: Phase,
    tx: mpsc::Sender<Done>,
    rx: mpsc::Receiver<Done>,
    next_check: f64,
    /// Later: not offered again this session.
    dismissed: Option<String>,
    downloaded: Arc<AtomicU64>,
    /// 0 = not known yet.
    total: Arc<AtomicU64>,
}

impl Default for Updater {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            phase: Phase::Idle,
            tx,
            rx,
            next_check: FIRST_CHECK_SECS,
            dismissed: None,
            downloaded: Arc::default(),
            total: Arc::default(),
        }
    }
}

fn feed_url() -> Option<String> {
    std::env::var("ONEPAINT_UPDATE_FEED").ok().filter(|s| !s.is_empty())
}

/// Why this build cannot update itself, if it can't.
fn unsupported() -> Option<&'static str> {
    if update::platform().is_none() {
        Some("There are no update downloads for this system.")
    } else if update::public_key().is_none() {
        Some("This build has no update signing key, so it cannot update itself.")
    } else {
        None
    }
}

impl Updater {
    /// Read the feed in the background. `manual`: Help ▸ Check for updates,
    /// which reports "latest" and errors too.
    pub fn check(&mut self, manual: bool) {
        if matches!(self.phase, Phase::Checking { .. } | Phase::Downloading(_) | Phase::Ready { .. }) {
            return;
        }
        if let Some(why) = unsupported() {
            if manual {
                self.phase = Phase::Note { text: why.into(), until: None, error: true };
            }
            return;
        }
        self.phase = Phase::Checking { manual };
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let url = feed_url().unwrap_or_else(|| update::FEED_URL.to_string());
            let platform = update::platform().unwrap_or_default();
            let result = crate::net::get_text(&url)
                .and_then(|t| update::parse_feed(&t))
                .and_then(|f| update::offer(&f, env!("CARGO_PKG_VERSION"), platform));
            let _ = tx.send(Done::Checked { manual, result });
        });
    }

    fn install(&mut self, offer: Offer) {
        let Some(key) = update::public_key() else { return };
        let platform = update::platform().unwrap_or_default();
        self.downloaded.store(0, Ordering::Relaxed);
        self.total.store(0, Ordering::Relaxed);
        self.phase = Phase::Downloading(offer.clone());
        let (tx, done, total) = (self.tx.clone(), self.downloaded.clone(), self.total.clone());
        std::thread::spawn(move || {
            let result = (|| {
                let target = update::install_target()?;
                let bytes = crate::net::download(&offer.asset.url, update::MAX_DOWNLOAD, |d, t| {
                    done.store(d, Ordering::Relaxed);
                    total.store(t.unwrap_or(0), Ordering::Relaxed);
                })?;
                update::verify(&bytes, &offer.asset.signature, key)?;
                let staged = update::stage(&bytes, platform, &target)?;
                Ok((staged, target))
            })();
            let _ = tx.send(Done::Staged(result));
        });
    }

    /// Swap in the staged version and start it. Called by `App::perform`
    /// once unsaved work is dealt with; `true` when the app should close.
    pub fn apply(&mut self) -> bool {
        let Phase::Ready { staged, target, .. } = &self.phase else { return false };
        match update::swap(staged, target).and_then(|t| update::relaunch(&t)) {
            Ok(()) => true,
            Err(e) => {
                self.phase = Phase::Note { text: e, until: None, error: true };
                false
            }
        }
    }

    /// The card offering a made-up version (`ONEPAINT_POPOVER=update`).
    pub fn show_sample(&mut self) {
        let asset = update::Asset { url: String::new(), signature: String::new() };
        let notes = Some("https://github.com/algorisys-oss/onepaint/releases".to_string());
        self.phase = Phase::Available(Offer { version: "9.9.9".into(), notes, asset });
    }

    /// Cancelled at the unsaved-changes prompt: offer the install again.
    pub fn back_to_offer(&mut self) {
        if let Phase::Ready { offer, .. } = &self.phase {
            self.phase = Phase::Available(offer.clone());
        }
    }
}

/// What a finished check shows. A background check stays quiet unless it
/// found a version not put off with Later; a manual one always answers.
fn after_check(manual: bool, result: Result<Option<Offer>, String>, dismissed: Option<&str>, now: f64) -> Phase {
    match result {
        Ok(Some(offer)) if manual || dismissed != Some(offer.version.as_str()) => Phase::Available(offer),
        Ok(_) if manual => Phase::Note {
            text: format!("onepaint {} is the latest version.", env!("CARGO_PKG_VERSION")),
            until: Some(now + NOTE_SECS),
            error: false,
        },
        Err(e) if manual => Phase::Note { text: format!("Could not check for updates: {e}"), until: None, error: true },
        _ => Phase::Idle,
    }
}

/// Poll the jobs and the schedule. Call once per frame.
pub fn tick(app: &mut App, ctx: &egui::Context) {
    let now = ctx.input(|i| i.time);
    let u = &mut app.updater;
    if now >= u.next_check {
        u.next_check = now + CHECK_EVERY_SECS;
        if !cfg!(debug_assertions) || feed_url().is_some() {
            u.check(false);
        }
    }
    let mut ready = false;
    while let Ok(done) = u.rx.try_recv() {
        match done {
            Done::Checked { manual, result } => u.phase = after_check(manual, result, u.dismissed.as_deref(), now),
            Done::Staged(Ok((staged, target))) => {
                if let Phase::Downloading(offer) = &u.phase {
                    u.phase = Phase::Ready { offer: offer.clone(), staged, target };
                    ready = true;
                }
            }
            Done::Staged(Err(e)) => u.phase = Phase::Note { text: format!("The update was not installed: {e}"), until: None, error: true },
        }
    }
    if let Phase::Note { until: Some(t), .. } = u.phase
        && now >= t
    {
        u.phase = Phase::Idle;
    }
    if matches!(u.phase, Phase::Checking { manual: true } | Phase::Downloading(_)) {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
    if ready {
        app.request(crate::Pending::InstallUpdate, ctx);
    }
}

/// The card in the bottom-right corner.
pub fn card(app: &mut App, ctx: &egui::Context) {
    let u = &app.updater;
    let show = match &u.phase {
        Phase::Idle | Phase::Ready { .. } => false,
        Phase::Checking { manual } => *manual,
        Phase::Available(o) => u.dismissed.as_deref() != Some(o.version.as_str()),
        _ => true,
    };
    if !show {
        return;
    }
    let mut install = None;
    let mut close = false;
    egui::Area::new(egui::Id::new("update-card")).anchor(Align2::RIGHT_BOTTOM, [-16.0, -40.0]).order(egui::Order::Foreground).show(
        ctx,
        |ui| {
            let t = Tokens::get(ctx);
            widgets::popover_frame(ui).show(ui, |ui| {
                ui.set_width(300.0);
                match &u.phase {
                    Phase::Checking { .. } => {
                        ui.label(RichText::new("Checking for updates…").color(t.fg));
                        widgets::progress_bar(ui, None, 300.0);
                    }
                    Phase::Available(o) => {
                        ui.label(RichText::new(format!("onepaint {} is available", o.version)).font(theme::semibold(13.5)).color(t.fg));
                        ui.label(RichText::new(format!("You have {}.", env!("CARGO_PKG_VERSION"))).color(t.fg_muted));
                        let notes = o.notes.as_deref().map(str::trim).filter(|n| !n.is_empty());
                        // The release job writes the release page's address.
                        if let Some(url) = notes.filter(|n| n.starts_with("https://")) {
                            if ui.link("What's new").clicked() {
                                ctx.open_url(egui::OpenUrl::new_tab(url));
                            }
                        } else if let Some(n) = notes {
                            ui.add_space(4.0);
                            egui::ScrollArea::vertical().max_height(120.0).show(ui, |ui| {
                                ui.add(egui::Label::new(RichText::new(n).color(t.fg_muted)).wrap());
                            });
                        }
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if widgets::primary_button(ui, "Install and restart", 150.0).clicked() {
                                install = Some(o.clone());
                            }
                            if widgets::secondary_button(ui, "Later", 80.0).clicked() {
                                close = true;
                            }
                        });
                    }
                    Phase::Downloading(o) => {
                        ui.label(RichText::new(format!("Downloading onepaint {}…", o.version)).color(t.fg));
                        let (d, total) = (u.downloaded.load(Ordering::Relaxed), u.total.load(Ordering::Relaxed));
                        // Size not known yet: an indeterminate bar (happypaint
                        // v0.215.0's "non-finite" fix).
                        let fraction = (total > 0).then(|| (d as f64 / total as f64).clamp(0.0, 1.0) as f32);
                        widgets::progress_bar(ui, fraction, 300.0);
                        ui.label(RichText::new(format!("{:.1} MB", d as f64 / 1e6)).color(t.fg_faint));
                    }
                    Phase::Note { text, error, .. } => {
                        ui.add(egui::Label::new(RichText::new(text).color(if *error { t.danger } else { t.fg })).wrap());
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if *error && ui.link("Release page").clicked() {
                                ctx.open_url(egui::OpenUrl::new_tab(update::RELEASES_URL));
                            }
                            if widgets::secondary_button(ui, "Close", 80.0).clicked() {
                                close = true;
                            }
                        });
                    }
                    Phase::Idle | Phase::Ready { .. } => {}
                }
            });
        },
    );
    let u = &mut app.updater;
    if let Some(o) = install {
        u.install(o);
    } else if close {
        if let Phase::Available(o) = &u.phase {
            u.dismissed = Some(o.version.clone());
        }
        u.phase = Phase::Idle;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer() -> Offer {
        Offer { version: "9.0.0".into(), notes: None, asset: update::Asset { url: "u".into(), signature: "s".into() } }
    }

    #[test]
    fn later_hides_that_version_from_background_checks_but_not_manual_ones() {
        assert_eq!(after_check(false, Ok(Some(offer())), Some("9.0.0"), 0.0), Phase::Idle);
        assert_eq!(after_check(false, Ok(Some(offer())), Some("8.0.0"), 0.0), Phase::Available(offer()));
        assert_eq!(after_check(true, Ok(Some(offer())), Some("9.0.0"), 0.0), Phase::Available(offer()));
    }

    #[test]
    fn only_a_manual_check_reports_latest_or_errors() {
        assert_eq!(after_check(false, Ok(None), None, 0.0), Phase::Idle);
        assert_eq!(after_check(false, Err("down".into()), None, 0.0), Phase::Idle);
        assert!(matches!(after_check(true, Ok(None), None, 1.0), Phase::Note { until: Some(t), error: false, .. } if t > 1.0));
        assert!(matches!(after_check(true, Err("down".into()), None, 0.0), Phase::Note { error: true, .. }));
    }

    #[test]
    fn cancelling_the_save_prompt_offers_the_install_again() {
        let mut u = Updater { phase: Phase::Ready { offer: offer(), staged: "s".into(), target: "t".into() }, ..Default::default() };
        u.back_to_offer();
        assert_eq!(u.phase, Phase::Available(offer()));
    }

    #[test]
    fn a_build_without_a_key_reports_it_on_a_manual_check_only() {
        if update::public_key().is_some() {
            return;
        }
        let mut u = Updater::default();
        u.check(false);
        assert_eq!(u.phase, Phase::Idle);
        u.check(true);
        assert!(matches!(u.phase, Phase::Note { error: true, .. }));
    }
}
