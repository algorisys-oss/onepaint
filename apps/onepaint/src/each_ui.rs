//! Transform Each (happypaint v0.252.0; Illustrator's Object ▸ Transform ▸
//! Transform Each): Select Shape ▸ Path ▾ ▸ Transform Each…. Scale, move,
//! rotate and reflect every selected object about its own reference
//! point; groups and symbol copies move as one. Random gives each object
//! its own amount (New amounts draws again). The canvas previews as a live
//! edit; OK keeps it as one undo step, Copy keeps the originals and adds
//! transformed copies, Cancel (or Esc) puts them back. Move distances are
//! in the ruler unit and take `10mm` and the like.

use crate::App;
use egui::RichText;
use onepaint_engine::Command;
use onepaint_engine::vector::edit::units_of;
use onepaint_engine::vector::transform_each::{TransformEachOptions, transform_each};
use onepaint_stroke::bezier::PathSpec;
use onepaint_stroke::effects::rng;
use onepaint_stroke::guide_lines::unit_factor;
use onepaint_ui_kit::inline::{inline_length, inline_number};
use onepaint_ui_kit::{Tokens, inline, theme, widgets};

/// An open Transform Each.
#[derive(Debug)]
pub struct Each {
    layer: String,
    sel: Vec<usize>,
    units: Vec<Vec<usize>>,
    /// The layer's shapes as they were.
    base: Vec<PathSpec>,
    pub opts: TransformEachOptions,
    pub seed: u32,
    /// What the canvas shows now.
    shown: Option<(TransformEachOptions, u32)>,
    /// A live edit is on the undo stack.
    previewed: bool,
}

impl Each {
    /// How many objects move (a group counts once).
    pub fn objects(&self) -> usize {
        self.units.len()
    }

    /// The transformed shapes by index (`None`: nothing changes).
    fn planned(&self) -> Option<std::collections::BTreeMap<usize, PathSpec>> {
        if self.opts.is_identity() {
            return None;
        }
        let mut r = rng(self.seed);
        Some(transform_each(&self.base, &self.units, &self.opts, &mut r))
    }
}

fn new_seed() -> u32 {
    let id = onepaint_doc::new_id();
    id.bytes().fold(2_166_136_261u32, |h, b| (h ^ u32::from(b)).wrapping_mul(16_777_619)) & 0x7fff_ffff
}

/// Path ▾ ▸ Transform Each…: open on the selection.
pub fn begin(app: &mut App, now: f64) {
    let layer = app.session.active().to_string();
    let sel = app.canvas.vector.sel.clone();
    if !app.session.is_path_layer(&layer) || sel.is_empty() || app.canvas.vector.layer() != Some(layer.as_str()) {
        app.notify("Select the shapes to transform, with Select Shape (A)", now);
        return;
    }
    if !app.session.is_editable_vector_layer(&layer) {
        app.notify("Layer is locked", now);
        return;
    }
    let base = app.session.paths(&layer);
    let tree = app.session.vector_tree(&layer);
    let scope = crate::vops::scope(&app.canvas.vector);
    let units = units_of(tree.as_deref(), &base, &sel, scope.as_deref());
    // A drag still coalescing must not take the preview into its step.
    let _ = app.session.execute(Command::SealHistory);
    app.each = Some(Each { layer, sel, units, base, opts: app.settings.transform_each, seed: new_seed(), shown: None, previewed: false });
}

/// Show the planned shapes on the canvas (a live edit) if they changed.
fn preview(app: &mut App, e: &mut Each) {
    let now = (e.opts, e.seed);
    if e.shown == Some(now) {
        return;
    }
    e.shown = Some(now);
    let planned = e.planned();
    if planned.is_none() && !e.previewed {
        return;
    }
    let mut specs = e.base.clone();
    for (i, s) in planned.into_iter().flatten() {
        if let Some(slot) = specs.get_mut(i) {
            *slot = s;
        }
    }
    let _ = app.session.execute(Command::SetPathObjects { id: e.layer.clone(), specs, tree: None, live: true });
    e.previewed = true;
}

/// OK (`commit`), Copy (`commit` and `copy`) or Cancel.
pub fn end(app: &mut App, mut e: Each, commit: bool, copy: bool) {
    if commit {
        preview(app, &mut e);
        app.settings.transform_each = e.opts;
        app.settings.save();
    }
    let planned = if commit { e.planned() } else { None };
    if planned.is_some() {
        // What Transform Again (Ctrl+D) repeats next.
        app.canvas.vector.again = Some(onepaint_engine::vector::transform_again::AgainStep::Each { options: e.opts, seed: e.seed, copy });
    }
    if e.previewed {
        let keep = planned.is_some() && !copy;
        let _ = app.session.execute(if keep { Command::SealHistory } else { Command::Undo });
    }
    let mut sel = e.sel.clone();
    if copy && let Some(planned) = planned {
        // The originals stay; the transformed copies go on top, selected.
        let copies: Vec<PathSpec> = planned.into_values().collect();
        let copies = onepaint_engine::vector::symbols::reinstance(&copies, &mut crate::symbols_ui::fresh_id);
        let n0 = e.base.len();
        sel = (n0..n0 + copies.len()).collect();
        let specs = e.base.iter().cloned().chain(copies).collect();
        let _ = app.session.execute(Command::SetPathObjects { id: e.layer.clone(), specs, tree: None, live: false });
    }
    app.canvas.vector.select(&e.layer, sel);
}

/// The dialog, while one is open.
pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(mut e) = app.each.take() else { return };
    let t = Tokens::get(ctx);
    let (unit, k, dec) = crate::align_ui::length_unit(app);
    let dpi = app.session.doc().dpi;
    let mut done: Option<(bool, bool)> = None;
    let mut reseed = false;
    let modal = egui::Modal::new(egui::Id::new("transform-each")).backdrop_color(t.shadow).frame(egui::Frame::NONE).show(ctx, |ui| {
        widgets::popover_frame(ui).show(ui, |ui| {
            ui.set_width(340.0);
            ui.label(RichText::new("Transform Each").font(theme::semibold(15.0)).color(t.fg));
            ui.add_space(4.0);
            let n = e.objects();
            let s = if n == 1 { "" } else { "s" };
            ui.label(
                RichText::new(format!("{n} object{s}, each about its own reference point. Groups move as one."))
                    .font(theme::medium(12.0))
                    .color(t.fg_muted),
            );
            ui.add_space(6.0);
            let o = &mut e.opts;
            widgets::section_label(ui, "Scale");
            ui.horizontal(|ui| {
                inline_number(ui, "Horizontal", &mut o.scale_x, -10000.0..=10000.0, " %", 2);
                inline_number(ui, "Vertical", &mut o.scale_y, -10000.0..=10000.0, " %", 2);
            });
            widgets::section_label(ui, "Move");
            let factor = |name: &str| unit_factor(name, &unit, dpi);
            ui.horizontal(|ui| {
                let tip = format!("In {unit} (View ▸ Units) · type 10mm, 2in, 12pt to use another");
                inline_length(ui, "Horizontal", &mut o.move_x, -1.0e6..=1.0e6, &unit, k, dec, &factor).on_hover_text(&tip);
                inline_length(ui, "Vertical", &mut o.move_y, -1.0e6..=1.0e6, &unit, k, dec, &factor).on_hover_text(&tip);
            });
            widgets::section_label(ui, "Rotate");
            inline_number(ui, "Angle", &mut o.angle, -3600.0..=3600.0, "°", 2).on_hover_text("Clockwise on screen");
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    widgets::toggle(ui, &mut o.reflect_x, "Reflect X");
                    widgets::toggle(ui, &mut o.reflect_y, "Reflect Y");
                    ui.horizontal(|ui| {
                        widgets::toggle(ui, &mut o.random, "Random")
                            .on_hover_text("Each object gets its own amount, between none and the values above");
                        if o.random && inline::chip(ui, "New amounts", false).on_hover_text("New random amounts").clicked() {
                            reseed = true;
                        }
                    });
                });
                let mut at = [(o.fx * 2.0).round().clamp(0.0, 2.0) as u8, (o.fy * 2.0).round().clamp(0.0, 2.0) as u8];
                if widgets::ref_point_picker(ui, &mut at) {
                    (o.fx, o.fy) = (f64::from(at[0]) / 2.0, f64::from(at[1]) / 2.0);
                }
            });
            ui.add_space(10.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::primary_button(ui, "OK", 64.0).clicked() {
                    done = Some((true, false));
                }
                if widgets::secondary_button(ui, "Copy", 64.0).on_hover_text("Keep the originals and add transformed copies").clicked() {
                    done = Some((true, true));
                }
                if widgets::secondary_button(ui, "Cancel", 64.0).clicked() {
                    done = Some((false, false));
                }
                if widgets::secondary_button(ui, "Reset", 64.0).clicked() {
                    e.opts = TransformEachOptions::default();
                }
            });
        });
    });
    if reseed {
        e.seed = new_seed();
    }
    // Esc or a click off the dialog cancels, unless a button answered.
    if modal.should_close() && done.is_none() {
        done = Some((false, false));
    }
    match done {
        Some((commit, copy)) => end(app, e, commit, copy),
        None => {
            preview(app, &mut e);
            app.each = Some(e);
        }
    }
}
