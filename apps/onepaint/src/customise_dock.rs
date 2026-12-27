//! Customise toolbar (happypaint v0.259.1, `customise-dock-dialog.tsx`):
//! tick the vector tools the dock shows. A group with every tool hidden
//! leaves the dock. Kept with the layout, so per device.

use crate::App;
use crate::tool_flyout::Fly;
use egui::RichText;
use onepaint_ui_kit::{Tokens, theme, widgets};

/// Is the tool `key` (`<group>:<tool>` or `tool:<name>`) left out?
pub fn hidden(app: &App, key: &str) -> bool {
    app.layout.hidden_tools.contains(key)
}

/// The dialog's groups: key and name of every tool that can be hidden.
fn groups() -> Vec<(&'static str, Vec<(String, &'static str)>)> {
    let of = |f: Fly| f.entries().iter().map(move |e| (format!("{}:{}", f.id(), e.key), e.label));
    let one = |k: &str, l: &'static str| (format!("tool:{k}"), l);
    vec![
        ("Select", of(Fly::Select).chain([one("move", "Move / transform")]).collect()),
        ("Draw", of(Fly::Draw).collect()),
        ("Shapes", of(Fly::Shapes).chain([one("connector", "Connector")]).collect()),
        ("Modify", of(Fly::Modify).collect()),
        ("Type and colour", of(Fly::Type).chain([one("eyedropper", "Eyedropper"), one("artboard", "Artboard")]).collect()),
    ]
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    if !app.customise_dock {
        return;
    }
    let t = Tokens::get(ctx);
    let mut done = false;
    let before = app.layout.hidden_tools.clone();
    let modal = egui::Modal::new(egui::Id::new("customise-dock")).backdrop_color(t.shadow).frame(egui::Frame::NONE).show(ctx, |ui| {
        widgets::popover_frame(ui).show(ui, |ui| {
            let wide = ui.ctx().content_rect().width() > 620.0;
            ui.set_width(if wide { 560.0 } else { 280.0 });
            ui.label(RichText::new("Customise the vector toolbar").font(theme::semibold(15.0)).color(t.fg));
            ui.label(
                RichText::new(
                    "Untick a tool to leave it out of the vector dock; its shortcut (if it has one) and the command palette still reach it. \
                     Navigation, the selection tools, undo and redo are shared with the paint dock and always show.",
                )
                .color(t.fg_muted),
            );
            ui.add_space(6.0);
            let all = groups();
            let room = (ui.ctx().content_rect().height() - 220.0).max(160.0);
            egui::ScrollArea::vertical().max_height(room).show(ui, |ui| {
                let cols = if wide { 3 } else { 1 };
                ui.columns(cols, |cs| {
                    for (i, (name, items)) in all.iter().enumerate() {
                        // Select and Draw, Shapes and Type, Modify.
                        let ui = &mut cs[if wide { [0, 0, 1, 2, 2][i] } else { 0 }];
                        widgets::section_label(ui, name);
                        for (key, label) in items {
                            let mut on = !app.layout.hidden_tools.contains(key);
                            if widgets::toggle(ui, &mut on, label).changed() {
                                if on {
                                    app.layout.hidden_tools.remove(key);
                                } else {
                                    app.layout.hidden_tools.insert(key.clone());
                                }
                            }
                        }
                        ui.add_space(8.0);
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!app.layout.hidden_tools.is_empty(), |ui| {
                    if widgets::secondary_button(ui, "Reset", 80.0).on_hover_text("Show every tool again").clicked() {
                        app.layout.hidden_tools.clear();
                    }
                });
                done = widgets::primary_button(ui, "Done", 80.0).clicked();
            });
        });
    });
    if before != app.layout.hidden_tools {
        app.layout.save();
    }
    if done || modal.should_close() {
        app.customise_dock = false;
    }
}
