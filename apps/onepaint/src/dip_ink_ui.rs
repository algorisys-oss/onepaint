//! Dip ink (happypaint v0.256.0): a nib that holds one dip of ink. The
//! toolbar's ink bottle and the ink well on the canvas show what is left,
//! and pressing either (or Q) dips the pen. The preferences live in the
//! settings; the ink on the nib lasts for the session, one nib for every ink
//! brush and every open drawing.

use egui::{Area, Color32, Id, Order, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use onepaint_brush::dip_ink::{DipInk, PER_DIP_DEFAULT, PER_DIP_MAX, PER_DIP_MIN, coerce_per_dip, is_ink_brush};
use onepaint_engine::{Command, Tool};
use onepaint_ui_kit::{Tokens, widgets};
use serde::{Deserialize, Serialize};

use crate::App;
use crate::keymap::{Action, combos_for, format_combo};

const WELL: f32 = 56.0;
/// A press on the well that moves further than this moves it, px.
const SLOP: f32 = 8.0;
/// Below this the gauge turns to the warning colour.
const LOW: f64 = 0.15;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub on: bool,
    pub per_dip: f64,
    /// Show the ink well on the canvas.
    pub well: bool,
    /// The well's top left in the window; `None`: its usual place.
    pub well_pos: Option<[f32; 2]>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self { on: false, per_dip: PER_DIP_DEFAULT, well: false, well_pos: None }
    }
}

impl Prefs {
    pub fn coerced(self) -> Self {
        Self { per_dip: coerce_per_dip(self.per_dip), well_pos: self.well_pos.filter(|p| p.iter().all(|v| v.is_finite())), ..self }
    }
}

/// The nib, and the well's press in progress.
#[derive(Clone, Copy, Debug)]
pub struct State {
    /// Ink on the nib, 0..1.
    pub level: f64,
    drag: Option<Drag>,
    /// The well flashes until this time after a dip.
    flash: f64,
}

#[derive(Clone, Copy, Debug)]
struct Drag {
    press: Pos2,
    grab: Vec2,
    moved: bool,
}

impl Default for State {
    fn default() -> Self {
        Self { level: 1.0, drag: None, flash: 0.0 }
    }
}

/// Strokes now run on dipped ink: the mode is on, with an ink brush.
pub fn shown(app: &App) -> bool {
    app.settings.dip_ink.on && app.session.tool() == Tool::Brush && is_ink_brush(&app.session.current_brush().id)
}

/// Full ink again.
pub fn dip(app: &mut App) {
    app.ink.level = 1.0;
}

/// Before the canvas takes input: the next stroke starts with this nib.
pub fn before_canvas(app: &mut App) {
    if app.session.is_stroking() {
        return;
    }
    let ink = shown(app).then(|| DipInk { per_dip: app.settings.dip_ink.per_dip, level: app.ink.level }.coerced());
    if app.session.dip_ink() != ink {
        let _ = app.session.execute(Command::SetDipInk { ink });
    }
}

/// After it: what the stroke has left on the nib.
pub fn after_canvas(app: &mut App) {
    if let Some(l) = app.session.ink_left() {
        app.ink.level = l;
    }
}

fn pct(level: f64) -> String {
    format!("{:.0}%", level * 100.0)
}

/// An ink bottle filled to `level`, 24 units to `r`'s side.
fn bottle(ui: &Ui, r: Rect, level: f64, line: Color32, ink: Color32) {
    let k = r.width() / 24.0;
    let at = |x: f32, y: f32| r.min + vec2(x, y) * k;
    let p = ui.painter();
    let h = 11.0 * level.clamp(0.0, 1.0) as f32;
    p.rect_filled(Rect::from_min_max(at(6.0, 21.0 - h), at(18.0, 21.0)), 1.0, ink);
    let body = [[9.0, 3.0], [15.0, 3.0], [15.0, 6.0], [18.0, 9.0], [18.0, 22.0], [6.0, 22.0], [6.0, 9.0], [9.0, 6.0]];
    let s = Stroke::new(1.6 * k, line);
    p.add(egui::Shape::closed_line(body.map(|[x, y]| at(x, y)).to_vec(), s));
    p.line_segment([at(8.5, 6.0), at(15.5, 6.0)], s);
}

fn ink_color(t: &Tokens, level: f64) -> Color32 {
    if level < LOW { t.warning } else { t.accent }
}

/// The toolbar's gauge; a press dips the nib.
pub fn button(app: &mut App, ui: &mut Ui, size: f32) {
    let t = Tokens::get(ui.ctx());
    let level = app.ink.level;
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Dip the pen, ink {}", pct(level))));
    if r.hovered() {
        ui.painter().rect_filled(rect, t.radius_sm, t.hover);
    }
    bottle(ui, Rect::from_center_size(rect.center(), Vec2::splat(20.0)), level, t.fg, ink_color(&t, level));
    let key = combos_for(Action::DipInk, &app.settings.keybindings).first().map(|c| format!(" ({})", format_combo(c))).unwrap_or_default();
    if r.on_hover_text(format!("Ink {} — press to dip the pen{key}", pct(level))).clicked() {
        dip(app);
    }
}

/// The ink well on the canvas: touch it to dip, drag it to move it. A
/// compact window always has it, its tool strip having no gauge.
pub fn well(app: &mut App, ctx: &egui::Context, screen: Rect, stage: Rect) {
    if !shown(app) || !(app.settings.dip_ink.well || crate::dock::compact(screen)) {
        app.ink.drag = None;
        return;
    }
    let t = Tokens::get(ctx);
    let now = ctx.input(|i| i.time);
    let keep = |p: Pos2| {
        pos2(
            p.x.clamp(screen.left(), (screen.right() - WELL).max(screen.left())),
            p.y.clamp(screen.top(), (stage.bottom() - WELL).max(screen.top())),
        )
    };
    let below = if crate::dock::compact(screen) { 60.0 } else { 16.0 };
    let home = pos2(stage.left() + 80.0, stage.bottom() - WELL - below);
    let mut at = keep(app.settings.dip_ink.well_pos.map_or(home, Pos2::from));
    let pointer = ctx.input(|i| i.pointer.interact_pos());
    if let (Some(d), Some(p)) = (&mut app.ink.drag, pointer) {
        d.moved |= p.distance(d.press) >= SLOP;
        if d.moved {
            at = keep(p - d.grab);
        }
    }
    let level = app.ink.level;
    let r = Area::new(Id::new("ink-well")).order(Order::Middle).fixed_pos(at).constrain(false).show(ctx, |ui| {
        let (rect, r) = ui.allocate_exact_size(Vec2::splat(WELL), Sense::click_and_drag());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Ink well, ink {}", pct(level))));
        let dipped = now < app.ink.flash;
        let ring = if dipped { t.accent } else { t.border };
        ui.painter().circle(rect.center(), WELL / 2.0 - 1.0, t.bg_elevated, Stroke::new(if dipped { 3.0 } else { 1.0 }, ring));
        bottle(ui, Rect::from_center_size(rect.center(), Vec2::splat(34.0)), level, t.fg, ink_color(&t, level));
        r
    });
    let r = r.inner;
    if r.is_pointer_button_down_on() {
        if let (None, Some(press)) = (app.ink.drag, pointer) {
            app.ink.drag = Some(Drag { press, grab: press - at, moved: false });
        }
    } else {
        // A slow press dips too: any press that didn't move the well.
        let press = app.ink.drag.take();
        if press.is_some_and(|d| d.moved) {
            app.settings.dip_ink.well_pos = Some([at.x, at.y]);
            app.settings.save();
        } else if press.is_some() || r.clicked() {
            dip(app);
            app.ink.flash = now + 0.35;
            ctx.request_repaint_after(std::time::Duration::from_millis(360));
        }
    }
    r.on_hover_text(format!("Touch with the pen to dip (ink {}); drag to move", pct(level)));
}

/// Brush settings ▸ Stroke, for an ink brush.
pub fn settings(app: &mut App, ui: &mut Ui) {
    let mut p = app.settings.dip_ink;
    let r = widgets::toggle(ui, &mut p.on, "Dip ink");
    r.on_hover_text("The nib holds one dip of ink: a line pales, then scratches as it runs out. Dip again with the ink bottle in the tool bar, or Q. For every ink brush");
    if p.on {
        let mut v = p.per_dip as f32;
        let show = |v: f32| format!("{:.1} strokes", (v * 2.0).round() / 2.0);
        if widgets::slider_row(ui, "Ink per dip", &mut v, PER_DIP_MIN as f32..=PER_DIP_MAX as f32, show).changed() {
            p.per_dip = (f64::from(v) * 2.0).round() / 2.0;
        }
        widgets::toggle(ui, &mut p.well, "Ink well on canvas")
            .on_hover_text("An ink well you touch with the pen to dip; drag it to move it");
    }
    if p != app.settings.dip_ink {
        if p.on && !app.settings.dip_ink.on {
            dip(app);
        }
        app.settings.dip_ink = p.coerced();
        app.settings.save();
    }
}
