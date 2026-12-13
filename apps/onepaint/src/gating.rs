//! Licence gating (happypaint `state/features.ts`, `locked-prompt.tsx`):
//! the vector tools need a licence, and without one a drawing holds 10
//! layers. A development build has everything unless run with
//! `ONEPAINT_AS_UNLICENSED=1`. Opening, viewing, saving and exporting are
//! never gated.

use crate::App;
use egui::{Align2, Area, Id, Order, pos2};
use onepaint_licence::features::{Access, Feature, limit_text, locked_text};
use onepaint_ui_kit::widgets;

/// How long the prompt stays up (s).
const PROMPT_SECS: f64 = 6.0;

/// Who is using the app now.
pub fn access(app: &App) -> Access {
    Access { licensed: app.licence.is_premium(), dev: cfg!(debug_assertions) && !app.as_unlicensed }
}

impl App {
    /// The gate for an entry point: true when `f` is available; otherwise
    /// says why, with a way to enter a licence.
    pub fn require(&mut self, f: Feature) -> bool {
        let a = access(self);
        if a.enabled(f) {
            return true;
        }
        if a.locked(f) {
            self.locked = Some((locked_text(f), self.clock + PROMPT_SECS));
        }
        false
    }

    /// The layer limit was hit.
    pub fn layer_limit_hit(&mut self) {
        self.locked = Some((limit_text(), self.clock + PROMPT_SECS));
    }
}

/// A menu label, marked when its feature needs a licence (happypaint marks
/// New vector layer and Import SVG).
pub fn label(app: &App, f: Feature, text: &str) -> String {
    if access(app).locked(f) { format!("{text} (licence)") } else { text.to_string() }
}

/// Keep the engine's layer limit in step with the licence (each frame).
pub fn sync(app: &mut App, now: f64) {
    app.clock = now;
    let a = access(app);
    app.session.set_layer_limit(a.layer_limit());
    app.canvas.access = a;
    if let Some(f) = app.canvas.locked_hit.take() {
        app.require(f);
    }
}

/// The locked prompt: why, Enter licence, and ×; it goes after 6 s.
pub fn prompt(app: &mut App, ctx: &egui::Context, screen: egui::Rect) {
    let Some((msg, until)) = app.locked.clone() else { return };
    let now = ctx.input(|i| i.time);
    if now > until {
        app.locked = None;
        return;
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(250));
    let mut enter = false;
    let mut close = false;
    Area::new(Id::new("locked-prompt"))
        .order(Order::Tooltip)
        .pivot(Align2::CENTER_BOTTOM)
        .fixed_pos(pos2(screen.center().x, screen.bottom() - crate::status_bar::HEIGHT - 64.0))
        .show(ctx, |ui| {
            widgets::popover_frame(ui).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(msg.as_str());
                    enter = widgets::primary_button(ui, "Enter licence", 0.0).clicked();
                    close = widgets::icon_label_button(ui, "x", "Dismiss", false, false).clicked();
                });
            });
        });
    if enter {
        app.locked = None;
        app.popover = Some(crate::Popover::Licence);
        app.licence.probe();
    } else if close {
        app.locked = None;
    }
}
