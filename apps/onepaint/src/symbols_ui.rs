//! Symbols (spec 66 V5, happypaint v0.242): Path ▾ ▸ New Symbol, Redefine
//! Symbol, Break Link to Symbol, Place, and the Symbols panel (place,
//! edit, rename, delete). Editing a copy (double-click it) updates every
//! copy when you leave.

use crate::App;
use crate::vselect::SymbolEdit;
use egui::{RichText, Ui};
use onepaint_engine::vector::symbols::{self, SymbolDef};
use onepaint_engine::{Command, Tool};
use onepaint_stroke::bezier::{Affine, PathSpec};
use onepaint_ui_kit::{Tokens, inline, theme, widgets};

/// A new symbol or copy id.
pub fn fresh_id() -> String {
    onepaint_doc::new_id().chars().filter(|c| c.is_ascii_alphanumeric()).take(8).collect()
}

/// Indices grown to whole symbol copies.
pub fn whole_copies(specs: &[PathSpec], indices: Vec<usize>) -> Vec<usize> {
    symbols::expand_to_instances(specs, &indices)
}

/// A copy's parts as JSON: what "changed" is measured against.
pub fn parts_json(specs: &[PathSpec], parts: &[usize]) -> String {
    let p: Vec<&PathSpec> = parts.iter().filter_map(|&i| specs.get(i)).collect();
    serde_json::to_string(&p).unwrap_or_default()
}

fn layers(app: &App) -> (Vec<String>, Vec<Vec<PathSpec>>) {
    app.session.vector_layers().into_iter().unzip()
}

fn entries(app: &App) -> Vec<symbols::SymbolEntry> {
    let (_, l) = layers(app);
    symbols::symbol_entries(&app.session.symbol_library(), &l)
}

/// Path ▾ ▸ New Symbol: the selection becomes one copy of a new symbol,
/// kept in the library (one undo step).
pub fn new_symbol(app: &mut App, now: f64) {
    if app.canvas.vector.sel.is_empty() {
        app.notify("Select shapes to make a symbol", now);
        return;
    }
    let Some(layer) = crate::vops::editable_or_say(app, now) else { return };
    let specs = app.session.paths(&layer);
    let sel = app.canvas.vector.sel.clone();
    let lib = entries(app);
    let name = symbols::next_symbol_name(lib.iter().map(|e| e.def.name.as_str()));
    let (id, instance) = (fresh_id(), fresh_id());
    let picked: Vec<PathSpec> = sel.iter().filter_map(|&i| specs.get(i).cloned()).collect();
    let parts = symbols::make_symbol(&picked, &name, &id, &instance);
    let mut next = specs.clone();
    for (&i, p) in sel.iter().zip(&parts) {
        next[i] = p.clone();
    }
    let master = symbols::make_symbol(&picked.iter().map(symbols::unlinked).collect::<Vec<_>>(), &name, &id, "");
    let library = symbols::upsert_symbol(&lib.into_iter().map(|e| e.def).collect::<Vec<_>>(), SymbolDef { id, name: name.clone(), master });
    let _ = app.session.execute(Command::Batch {
        commands: vec![
            Command::SetPathObjects { id: layer, specs: next, tree: None, live: false },
            Command::SetSymbolLibrary { symbols: library },
        ],
    });
    app.notify(format!("{name} made — copy, duplicate or Place it; Redefine Symbol updates every copy"), now);
}

/// Rebuild every other copy from the copy at `source` on `layer` (one undo
/// step).
fn redefine_from(app: &mut App, layer: &str, source: &[usize], now: f64) {
    let (ids, all) = layers(app);
    let Some(li) = ids.iter().position(|i| i == layer) else { return };
    let src = &all[li];
    let Some(link) = symbols::sole_instance(src, source).cloned() else {
        app.notify("Select one symbol instance (all of it) to redefine from", now);
        return;
    };
    let Some(master) = symbols::instance_master(src, source) else {
        app.notify("That instance is squashed flat — it cannot redefine the symbol", now);
        return;
    };
    let changed = symbols::redefine_symbol(&all, src, source).unwrap_or_default();
    if changed.keys().any(|&k| !app.session.is_editable_vector_layer(&ids[k])) {
        app.notify("A layer with copies is locked", now);
        return;
    }
    // The other copies, every layer.
    let others = symbols::instance_counts(&all).get(&link.id).copied().unwrap_or(1).saturating_sub(1);
    let master = master
        .into_iter()
        .map(|p| PathSpec {
            symbol: p.symbol.map(|l| onepaint_stroke::bezier::SymbolLink { instance: String::new(), transform: Affine::default(), ..l }),
            ..p
        })
        .collect();
    let lib: Vec<SymbolDef> = entries(app).into_iter().map(|e| e.def).collect();
    let library = symbols::upsert_symbol(&lib, SymbolDef { id: link.id.clone(), name: link.name.clone(), master });
    let mut commands: Vec<Command> =
        changed.into_iter().map(|(k, specs)| Command::SetPathObjects { id: ids[k].clone(), specs, tree: None, live: false }).collect();
    commands.push(Command::SetSymbolLibrary { symbols: library });
    let _ = app.session.execute(Command::Batch { commands });
    let msg = match others {
        0 => format!("{} updated — Place makes the new version", link.name),
        1 => format!("{}: updated 1 copy", link.name),
        n => format!("{}: updated {n} copies", link.name),
    };
    app.notify(msg, now);
}

/// Path ▾ ▸ Redefine Symbol: from the selected copy.
pub fn redefine(app: &mut App, now: f64) {
    let Some(layer) = crate::vops::editable_or_say(app, now) else { return };
    let sel = app.canvas.vector.sel.clone();
    redefine_from(app, &layer, &sel, now);
}

/// A symbol copy left after editing it: redefine when it changed.
pub fn finish_edit(app: &mut App, now: f64) {
    let Some(e) = app.canvas.vector.pending_redefine.take() else { return };
    finish(app, e, now);
}

fn finish(app: &mut App, e: SymbolEdit, now: f64) {
    let specs = app.session.paths(&e.layer);
    let parts: Vec<usize> =
        (0..specs.len()).filter(|&i| specs[i].symbol.as_ref().is_some_and(|l| l.id == e.id && l.instance == e.instance)).collect();
    if parts.is_empty() {
        app.notify("The symbol copy was deleted — the other copies stay as they were", now);
        return;
    }
    if parts_json(&specs, &parts) != e.before {
        redefine_from(app, &e.layer, &parts, now);
    }
}

/// Path ▾ ▸ Break Link to Symbol: the selected copies become plain shapes.
pub fn break_link(app: &mut App, now: f64) {
    let Some(layer) = crate::vops::editable_or_say(app, now) else { return };
    let specs = app.session.paths(&layer);
    let sel = app.canvas.vector.sel.clone();
    if !sel.iter().any(|&i| specs.get(i).is_some_and(|s| s.symbol.is_some())) {
        app.notify("Select a symbol instance", now);
        return;
    }
    let next =
        specs.iter().enumerate().map(|(i, s)| if sel.contains(&i) { PathSpec { symbol: None, ..s.clone() } } else { s.clone() }).collect();
    crate::vselect::commit(&mut app.session, &layer, next, false);
}

/// Place a new copy of symbol `id`, centred in the view, selected. Without
/// a usable vector layer, one is made.
pub fn place(app: &mut App, id: &str, now: f64) {
    let (_, all) = layers(app);
    let Some(master) = symbols::library_master(&app.session.symbol_library(), &all, id).filter(|m| !m.is_empty()) else { return };
    let active = app.session.active().to_string();
    if !app.session.is_editable_vector_layer(&active) {
        let _ = app.session.execute(Command::CreateVectorLayer { name: None });
    }
    let layer = app.session.active().to_string();
    let v = app.canvas.view;
    let c = v.screen_to_doc([v.view_size[0] / 2.0, v.view_size[1] / 2.0]);
    let Some(b) = onepaint_engine::vector::select::geometry_box(&master) else { return };
    let m = Affine { e: c[0] - (b[0] + b[2] / 2.0), f: c[1] - (b[1] + b[3] / 2.0), ..Affine::default() };
    let placed = symbols::place_instance(&master, &m, &fresh_id());
    if app.session.tool() != Tool::SelectShape {
        app.set_tool(Tool::SelectShape);
    }
    app.canvas.vector.sync(&app.session);
    crate::vselect::add_and_select(app, &layer, placed);
    let name = placed_name(app, id);
    app.notify(format!("Placed {name}"), now);
}

fn placed_name(app: &App, id: &str) -> String {
    entries(app).into_iter().find(|e| e.def.id == id).map(|e| e.def.name).unwrap_or_default()
}

/// The Symbols panel's Edit: select the first copy and edit it in place.
pub fn edit(app: &mut App, id: &str, now: f64) {
    // The active layer's copy if it has one; never a locked layer, or a
    // locked or hidden copy, which the canvas would not let you pick.
    let active = app.session.active().to_string();
    let mut layers = app.session.vector_layers();
    layers.sort_by_key(|(l, _)| *l != active);
    for (layer, specs) in layers {
        if !app.session.is_editable_vector_layer(&layer) {
            continue;
        }
        let of = |s: &PathSpec| s.symbol.as_ref().is_some_and(|l| l.id == id) && !s.locked && !s.hidden;
        let Some(first) = specs.iter().position(of) else { continue };
        let parts = symbols::instance_parts(&specs, first);
        let Some(link) = specs[first].symbol.clone() else { continue };
        if app.session.active() != layer {
            let _ = app.session.execute(Command::SetActiveLayer { id: layer.clone() });
        }
        if app.session.tool() != Tool::SelectShape {
            app.set_tool(Tool::SelectShape);
        }
        let vs = &mut app.canvas.vector;
        vs.sync(&app.session);
        let before = parts_json(&specs, &parts);
        let e = SymbolEdit { layer: layer.clone(), id: link.id.clone(), instance: link.instance.clone(), before };
        vs.isolation = Some(crate::vselect::Isolation { group: String::new(), name: link.name.clone(), symbol: Some(e) });
        vs.select(&layer, vec![first]);
        if let Some(b) = onepaint_engine::vector::select::geometry_box(parts.iter().filter_map(|&i| specs.get(i))) {
            app.canvas.view.centre_on([b[0] + b[2] / 2.0, b[1] + b[3] / 2.0]);
        }
        app.notify(format!("Editing {} — every copy updates when you leave (Esc)", link.name), now);
        return;
    }
    app.notify("No copy to edit — Place one first", now);
}

fn rename(app: &mut App, id: &str, name: &str) {
    let (ids, all) = layers(app);
    let (lib, changed) = symbols::rename_symbol(&app.session.symbol_library(), &all, id, name);
    let mut commands: Vec<Command> =
        changed.into_iter().map(|(k, specs)| Command::SetPathObjects { id: ids[k].clone(), specs, tree: None, live: false }).collect();
    commands.push(Command::SetSymbolLibrary { symbols: lib });
    let _ = app.session.execute(Command::Batch { commands });
}

fn delete(app: &mut App, id: &str, now: f64) {
    let (_, all) = layers(app);
    let lib: Vec<SymbolDef> = entries(app).into_iter().map(|e| e.def).collect();
    match symbols::delete_symbol(&lib, &all, id) {
        Some(next) => {
            let _ = app.session.execute(Command::SetSymbolLibrary { symbols: next });
        }
        None => app.notify("Delete or Break Link on its copies first — a symbol in use stays in the library", now),
    }
}

/// Path ▾'s symbol items: labels, and what each does.
pub fn menu_items(app: &App) -> Vec<(String, MenuAction)> {
    let mut out = vec![
        ("New Symbol".to_string(), MenuAction::New),
        ("Redefine Symbol".into(), MenuAction::Redefine),
        ("Break Link to Symbol".into(), MenuAction::BreakLink),
    ];
    let list = entries(app);
    out.push((format!("Symbols… ({})", list.len()), MenuAction::Panel));
    out.extend(list.into_iter().map(|e| (format!("Place {} (×{})", e.def.name, e.instances), MenuAction::Place(e.def.id))));
    out
}

#[derive(Clone, Debug, PartialEq)]
pub enum MenuAction {
    New,
    Redefine,
    BreakLink,
    Panel,
    Place(String),
}

pub fn run(app: &mut App, a: MenuAction, now: f64) {
    if !app.require(onepaint_licence::features::Feature::VectorSymbols) {
        return;
    }
    match a {
        MenuAction::New => new_symbol(app, now),
        MenuAction::Redefine => redefine(app, now),
        MenuAction::BreakLink => break_link(app, now),
        MenuAction::Panel => crate::menus::open_panel(app, crate::layout::PanelId::Symbols),
        MenuAction::Place(id) => place(app, &id, now),
    }
}

/// The Symbols panel: every symbol with its copy count; Place, Edit,
/// Rename, Delete.
pub fn panel(app: &mut App, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    crate::dock::fit_width(ui, 280.0);
    let now = ui.input(|i| i.time);
    let list = entries(app);
    if list.is_empty() {
        ui.label(
            RichText::new("No symbols yet. Select shapes with Select Shape (V), then Path ▾ ▸ New Symbol.")
                .font(theme::medium(12.0))
                .color(t.fg_muted),
        );
        return;
    }
    for e in list {
        let id = e.def.id.clone();
        let renaming = app.symbol_rename.as_ref().is_some_and(|(i, _)| *i == id);
        ui.horizontal(|ui| {
            if renaming {
                let mut buf = app.symbol_rename.as_ref().map(|r| r.1.clone()).unwrap_or_default();
                let r = ui.add(egui::TextEdit::singleline(&mut buf).desired_width(140.0));
                if !r.has_focus() && !r.lost_focus() {
                    r.request_focus();
                }
                if r.lost_focus() {
                    app.symbol_rename = None;
                    if !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        rename(app, &id, &buf);
                    }
                } else {
                    app.symbol_rename = Some((id.clone(), buf));
                }
            } else {
                ui.label(RichText::new(&e.def.name).font(theme::medium(12.5)).color(t.fg));
                ui.label(RichText::new(format!("×{}", e.instances)).font(theme::medium(11.0)).color(t.fg_faint));
            }
        });
        ui.horizontal(|ui| {
            if inline::chip(ui, "Place", false).on_hover_text(format!("Place {}", e.def.name)).clicked() {
                place(app, &id, now);
            }
            if inline::chip(ui, "Edit", false).on_hover_text(format!("Edit {}", e.def.name)).clicked() {
                edit(app, &id, now);
            }
            if inline::chip(ui, "Rename", false).on_hover_text(format!("Rename {}", e.def.name)).clicked() {
                app.symbol_rename = Some((id.clone(), e.def.name.clone()));
            }
            if inline::chip(ui, "Delete", false).on_hover_text(format!("Delete {}", e.def.name)).clicked() {
                delete(app, &id, now);
            }
        });
        widgets::hairline(ui);
    }
}
