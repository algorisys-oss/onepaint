//! Recolour Artwork (happypaint v0.246.0): Select Shape ▸ Path ▾ ▸
//! Recolour Artwork…. The selection's colours (or the whole layer's) as a
//! list, a new colour per row, and a hue / saturation / lightness shift
//! over all of them. The canvas previews each change as a live edit; OK
//! seals it as one undo step, Cancel (or Esc) puts the shapes back.

use crate::App;
use egui::RichText;
use onepaint_color::Rgba;
use onepaint_engine::Command;
use onepaint_engine::vector::recolor::{self, ArtColor, ColorKey, HslShift, Rgb};
use onepaint_licence::features::Feature;
use onepaint_stroke::bezier::PathSpec;
use onepaint_ui_kit::widgets::{self, Hsv};
use onepaint_ui_kit::{Tokens, inline, theme};
use std::collections::HashMap;

/// An open Recolour Artwork.
#[derive(Debug)]
pub struct Recolor {
    layer: String,
    indices: Vec<usize>,
    /// The shapes as they were, by `indices`.
    base: Vec<PathSpec>,
    pub rows: Vec<ArtColor>,
    pub picks: HashMap<ColorKey, Rgb>,
    pub shift: HslShift,
    /// The row whose colour picker is open.
    editing: Option<(ColorKey, Hsv)>,
    /// The map the canvas shows now.
    shown: HashMap<ColorKey, Rgb>,
    /// A live edit is on the undo stack.
    previewed: bool,
    sel: Vec<usize>,
}

impl Recolor {
    pub fn planned(&self) -> HashMap<ColorKey, Rgb> {
        recolor::planned_map(&self.rows, &self.picks, self.shift)
    }
}

/// Path ▾ ▸ Recolour Artwork…: open on the selection, or the whole active
/// layer when nothing is selected.
pub fn begin(app: &mut App, now: f64) {
    if !app.require(Feature::VectorSwatches) {
        return;
    }
    let layer = app.session.active().to_string();
    if !app.session.is_path_layer(&layer) {
        app.notify("Recolour Artwork works on a vector layer — pick one", now);
        return;
    }
    if !app.session.is_editable_vector_layer(&layer) {
        app.notify("Layer is locked", now);
        return;
    }
    let specs = app.session.paths(&layer);
    let sel: Vec<usize> = if app.canvas.vector.layer() == Some(layer.as_str()) { app.canvas.vector.sel.clone() } else { Vec::new() };
    let indices: Vec<usize> = if sel.is_empty() { (0..specs.len()).collect() } else { sel.clone() };
    let base: Vec<PathSpec> = indices.iter().filter_map(|&i| specs.get(i).cloned()).collect();
    let rows = recolor::collect_colors(&base);
    if rows.is_empty() {
        let msg = if sel.is_empty() { "No shapes with colour on this layer" } else { "The selection has no colours to change" };
        app.notify(msg, now);
        return;
    }
    // A drag still coalescing must not take the preview into its step.
    let _ = app.session.execute(Command::SealHistory);
    app.recolor = Some(Recolor {
        layer,
        indices,
        base,
        rows,
        picks: HashMap::new(),
        shift: HslShift::default(),
        editing: None,
        shown: HashMap::new(),
        previewed: false,
        sel,
    });
}

/// Show `r`'s planned colours on the canvas (a live edit) if they changed.
fn preview(app: &mut App, r: &mut Recolor) {
    let map = r.planned();
    if map == r.shown {
        return;
    }
    let next = recolor::remap_colors(&r.base, &map);
    let mut specs = app.session.paths(&r.layer);
    for (&i, s) in r.indices.iter().zip(next) {
        if let Some(slot) = specs.get_mut(i) {
            *slot = s;
        }
    }
    let _ = app.session.execute(Command::SetPathObjects { id: r.layer.clone(), specs, tree: None, live: true });
    r.shown = map;
    r.previewed = true;
}

/// OK (`commit`) keeps what the dialog shows as one undo step; Cancel puts
/// the shapes back and leaves no step.
pub fn end(app: &mut App, mut r: Recolor, commit: bool) {
    if commit {
        preview(app, &mut r);
    }
    if r.previewed {
        let keep = commit && !r.shown.is_empty();
        let _ = app.session.execute(if keep { Command::SealHistory } else { Command::Undo });
    }
    if !r.sel.is_empty() {
        app.canvas.vector.select(&r.layer, r.sel.clone());
    }
}

fn rgba(c: Rgb) -> Rgba {
    Rgba { r: c[0], g: c[1], b: c[2], a: 1.0 }
}

/// The dialog, while one is open.
pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(mut r) = app.recolor.take() else { return };
    let t = Tokens::get(ctx);
    let mut done: Option<bool> = None;
    let modal = egui::Modal::new(egui::Id::new("recolor-artwork")).backdrop_color(t.shadow).frame(egui::Frame::NONE).show(ctx, |ui| {
        widgets::popover_frame(ui).show(ui, |ui| {
            ui.set_width(360.0);
            ui.label(RichText::new("Recolour Artwork").font(theme::semibold(15.0)).color(t.fg));
            ui.add_space(4.0);
            let n = r.rows.len();
            let s = if n == 1 { "" } else { "s" };
            ui.label(
                RichText::new(format!(
                    "{n} colour{s} in the shapes. Pick a new colour for any of them; Hue, Saturation and Lightness move them all."
                ))
                .color(t.fg_muted),
            );
            ui.add_space(8.0);
            let planned = r.planned();
            let shifted = !r.shift.is_none();
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                for row in r.rows.clone() {
                    let hex = recolor::key_hex(row.key);
                    let picked = r.picks.get(&row.key).copied();
                    ui.horizontal(|ui| {
                        widgets::color_cell(ui, rgba(row.color), egui::vec2(22.0, 22.0), false, &hex).on_hover_text(&hex);
                        ui.label(RichText::new("→").color(t.fg_faint));
                        let open = r.editing.as_ref().is_some_and(|(k, _)| *k == row.key);
                        let new = picked.unwrap_or(row.color);
                        if widgets::color_cell(ui, rgba(new), egui::vec2(22.0, 22.0), open, &format!("New colour for {hex}"))
                            .on_hover_text("Pick a new colour")
                            .clicked()
                        {
                            r.editing = if open { None } else { Some((row.key, Hsv::from_rgba(rgba(new)))) };
                        }
                        if shifted {
                            let fin = planned.get(&row.key).copied().unwrap_or(row.color);
                            let fhex = recolor::key_hex(recolor::color_key(fin));
                            widgets::color_cell(ui, rgba(fin), egui::vec2(14.0, 22.0), false, &format!("After the shift: {fhex}"))
                                .on_hover_text(format!("After Hue / Saturation / Lightness: {fhex}"));
                        }
                        let uses = if row.uses == 1 { "1 use".to_string() } else { format!("{} uses", row.uses) };
                        ui.label(RichText::new(uses).font(theme::medium(11.5)).color(t.fg_faint));
                        if picked.is_some() && inline::chip(ui, "Keep", false).on_hover_text(format!("Back to {hex}")).clicked() {
                            r.picks.remove(&row.key);
                            r.editing = None;
                        }
                    });
                    if let Some((_, hsv)) = r.editing.as_mut().filter(|(k, _)| *k == row.key)
                        && widgets::color_picker(ui, hsv, 150.0)
                    {
                        let c = hsv.to_rgba();
                        r.picks.insert(row.key, [c.r, c.g, c.b]);
                    }
                }
            });
            ui.add_space(8.0);
            let slide = |ui: &mut egui::Ui, label: &str, v: &mut f64, lim: f32| {
                let mut f = *v as f32;
                widgets::slider_row(ui, label, &mut f, -lim..=lim, |x| format!("{:+.0}", x.round()));
                *v = f64::from(f.round());
            };
            slide(ui, "Hue", &mut r.shift.hue, 180.0);
            slide(ui, "Saturation", &mut r.shift.saturation, 100.0);
            slide(ui, "Lightness", &mut r.shift.lightness, 100.0);
            ui.add_space(12.0);
            let changed = !r.planned().is_empty();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled_ui(changed, |ui| widgets::primary_button(ui, "OK", 80.0)).inner.clicked() {
                    done = Some(true);
                }
                if widgets::secondary_button(ui, "Cancel", 80.0).clicked() {
                    done = Some(false);
                }
                if widgets::secondary_button(ui, "Reset", 80.0).clicked() {
                    r.picks.clear();
                    r.shift = HslShift::default();
                    r.editing = None;
                }
            });
        });
    });
    if modal.should_close() {
        done = done.or(Some(false));
    }
    match done {
        Some(commit) => end(app, r, commit),
        None => {
            preview(app, &mut r);
            app.recolor = Some(r);
        }
    }
}
