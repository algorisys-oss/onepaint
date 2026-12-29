//! The Appearance panel (happypaint v0.250.0, Effects v0.251.0): the
//! selected shape's fills and strokes as a stack, front at the top. Add a
//! fill or a stroke, recolour one, change its width or opacity, hide it,
//! move it up or down, delete it; the shape's own fill and stroke are one
//! row that moves like the others. Effects: one drop shadow and one roughen
//! per shape. With several shapes selected the first is listed and each
//! change goes to every shape that has that row. Each change is one undo
//! step (a dragged number is one step when the drag ends).

use crate::App;
use egui::{RichText, Ui};
use onepaint_color::Rgba;
use onepaint_engine::Command;
use onepaint_licence::features::Feature;
use onepaint_stroke::appearance::{can_expand, expand_appearance, expand_drops_shadow, stack_of, with_appearance};
use onepaint_stroke::bezier::{AppearanceEntry, PathFill, PathSpec, PathStroke, StrokeKind};
use onepaint_stroke::effects::{ROUGHEN_DEFAULT, SHADOW_DEFAULT, ShapeEffect};
use onepaint_stroke::envelope::EnvelopeMode;
use onepaint_ui_kit::widgets::Hsv;
use onepaint_ui_kit::{Tokens, inline, theme, widgets};

/// What the open colour picker paints.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// The stack entry at this index (a stroke or a fill).
    Entry(usize, bool),
    Shadow,
}

#[derive(Debug, Default)]
pub struct PanelState {
    /// The colour being picked; Apply paints it.
    pub pick: Option<(Pick, Hsv)>,
}

/// Path ▾ ▸ Appearance….
pub fn open(app: &mut App) {
    if app.require(Feature::VectorAppearance) {
        crate::menus::open_panel(app, crate::layout::PanelId::Appearance);
    }
}

/// The active vector layer and its selection, if any.
fn selection(app: &App) -> Option<(String, Vec<usize>)> {
    let layer = app.session.active().to_string();
    let sel = app.canvas.vector.sel.clone();
    (app.session.is_path_layer(&layer) && !sel.is_empty() && app.canvas.vector.layer() == Some(layer.as_str())).then_some((layer, sel))
}

/// Change each selected shape with `f` (None: unchanged); one step, or a
/// live one while a number is dragged. False when nothing changed.
fn edit_specs(app: &mut App, what: &str, live: bool, now: f64, f: impl Fn(&PathSpec) -> Option<PathSpec>) -> bool {
    let Some((layer, sel)) = selection(app) else {
        app.notify(format!("Select shapes to change their {what}"), now);
        return false;
    };
    if !app.session.is_editable_vector_layer(&layer) {
        app.notify("Layer is locked", now);
        return false;
    }
    let mut specs = app.session.paths(&layer);
    let mut changed = false;
    for &i in &sel {
        if let Some(next) = specs.get(i).and_then(&f)
            && specs[i] != next
        {
            specs[i] = next;
            changed = true;
        }
    }
    if changed {
        let _ = app.session.execute(Command::SetPathObjects { id: layer.clone(), specs, tree: None, live });
        app.canvas.vector.select(&layer, sel);
    }
    changed
}

/// Change each selected shape's stack (`editAppearance`).
pub fn edit_stack(app: &mut App, live: bool, now: f64, f: impl Fn(&mut Vec<AppearanceEntry>) -> bool) -> bool {
    edit_specs(app, "appearance", live, now, |spec| {
        let mut st = stack_of(spec);
        f(&mut st).then(|| with_appearance(spec, &st)).filter(|out| out.appearance != spec.appearance)
    })
}

/// Change each selected shape's effects (`editEffects`).
pub fn edit_effects(app: &mut App, live: bool, now: f64, f: impl Fn(&mut Vec<ShapeEffect>) -> bool) -> bool {
    edit_specs(app, "effects", live, now, |spec| {
        let mut list = spec.effects.clone().unwrap_or_default();
        f(&mut list).then(|| PathSpec { effects: (!list.is_empty()).then_some(list), ..spec.clone() })
    })
}

/// Change entry `k` when it is of the same kind as `like` (`atIndex`);
/// `f` returning false deletes it.
fn at_index(st: &mut Vec<AppearanceEntry>, k: usize, like: &AppearanceEntry, f: impl Fn(&mut AppearanceEntry) -> bool) -> bool {
    let Some(e) = st.get_mut(k).filter(|e| std::mem::discriminant(*e) == std::mem::discriminant(like)) else { return false };
    if !f(e) {
        st.remove(k);
    }
    true
}

/// The entry's own paint, as (colour, opacity).
fn paint(e: &AppearanceEntry) -> Option<([f32; 3], f32)> {
    match e {
        AppearanceEntry::Fill { fill, .. } => Some((fill.color, fill.opacity)),
        AppearanceEntry::Stroke { stroke, .. } => Some((stroke.color, stroke.opacity)),
        AppearanceEntry::Base => None,
    }
}

fn set_hidden(e: &mut AppearanceEntry, on: bool) {
    if let AppearanceEntry::Fill { hidden, .. } | AppearanceEntry::Stroke { hidden, .. } = e {
        *hidden = on;
    }
}

/// + Fill / + Stroke: a paint in the foreground colour, on top.
pub fn add(app: &mut App, stroke: bool, now: f64) {
    if !app.require(Feature::VectorAppearance) {
        return;
    }
    let c = app.session.color();
    let color = [c.r, c.g, c.b];
    let entry = if stroke {
        let s = PathStroke { kind: Some(StrokeKind::Plain), size: 4.0, color, opacity: 1.0, ..Default::default() };
        AppearanceEntry::Stroke { stroke: s, hidden: false }
    } else {
        AppearanceEntry::Fill { fill: PathFill { color, opacity: 1.0, ..Default::default() }, hidden: false }
    };
    edit_stack(app, false, now, |st| {
        st.push(entry.clone());
        true
    });
}

/// Move entry `k` toward the front (`dir` 1) or the back (−1).
pub fn move_entry(app: &mut App, k: usize, like: &AppearanceEntry, dir: isize, now: f64) {
    edit_stack(app, false, now, |st| {
        let j = k as isize + dir;
        let same = st.get(k).is_some_and(|e| std::mem::discriminant(e) == std::mem::discriminant(like));
        if !same || j < 0 || j as usize >= st.len() {
            return false;
        }
        st.swap(k, j as usize);
        true
    });
}

/// Expand Appearance: one shape per fill and stroke (and a roughen made
/// real), the new shapes selected.
pub fn expand(app: &mut App, now: f64) {
    let Some((layer, sel)) = selection(app) else {
        app.notify("Select shapes to expand their appearance", now);
        return;
    };
    if !app.session.is_editable_vector_layer(&layer) {
        app.notify("Layer is locked", now);
        return;
    }
    let mut out = Vec::new();
    let mut picked = Vec::new();
    let (mut changed, mut dropped) = (false, false);
    for (i, spec) in app.session.paths(&layer).into_iter().enumerate() {
        let on = sel.contains(&i);
        if !on || !can_expand(&spec) {
            if on {
                picked.push(out.len());
            }
            out.push(spec);
            continue;
        }
        changed = true;
        dropped |= expand_drops_shadow(&spec);
        for s in expand_appearance(&spec) {
            picked.push(out.len());
            out.push(s);
        }
    }
    if !changed {
        app.notify("No extra fills, strokes or roughen to expand", now);
        return;
    }
    let _ = app.session.execute(Command::SetPathObjects { id: layer.clone(), specs: out, tree: None, live: false });
    app.canvas.vector.select(&layer, picked);
    if dropped {
        app.notify("Expanded. The drop shadow cannot be a shape and was removed (undo to keep it)", now);
    }
}

/// A new roughen seed (`newSeed`): any whole number below 2³¹.
fn new_seed() -> f64 {
    let id = onepaint_doc::new_id();
    let h = id.bytes().fold(2_166_136_261u32, |h, b| (h ^ u32::from(b)).wrapping_mul(16_777_619));
    f64::from(h & 0x7fff_ffff)
}

/// The effects this panel edits; a shape has at most one of each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fx {
    Shadow,
    Roughen,
    Distort,
    Puppet,
}

fn fx_of(e: &ShapeEffect) -> Option<Fx> {
    match e {
        ShapeEffect::Shadow { .. } => Some(Fx::Shadow),
        ShapeEffect::Roughen { .. } => Some(Fx::Roughen),
        ShapeEffect::Envelope(_) => Some(Fx::Distort),
        ShapeEffect::Puppet(_) => Some(Fx::Puppet),
        ShapeEffect::Other(_) => None,
    }
}

/// + Shadow / + Roughen, on each selected shape without one.
pub fn add_effect(app: &mut App, fx: Fx, now: f64) {
    if !app.require(Feature::VectorAppearance) {
        return;
    }
    let seed = new_seed();
    edit_effects(app, false, now, |l| {
        if l.iter().any(|e| fx_of(e) == Some(fx)) {
            return false;
        }
        // The shadow first, the roughen after: the order is not drawn, but a
        // stable one keeps the file tidy.
        if fx == Fx::Shadow {
            let d = SHADOW_DEFAULT;
            l.insert(0, ShapeEffect::Shadow { dx: d.dx, dy: d.dy, blur: d.blur, color: d.color, opacity: d.opacity, hidden: false });
        } else {
            let d = ROUGHEN_DEFAULT;
            l.push(ShapeEffect::Roughen { size: d.size, detail: d.detail, smooth: d.smooth, seed, hidden: false });
        }
        true
    });
}

/// Change the shape's `fx` with `f`; false from `f` deletes it.
pub fn change_effect(app: &mut App, fx: Fx, live: bool, now: f64, f: impl Fn(&mut ShapeEffect) -> bool) -> bool {
    edit_effects(app, live, now, |l| {
        let Some(i) = l.iter().position(|e| fx_of(e) == Some(fx)) else { return false };
        if !f(&mut l[i]) {
            l.remove(i);
        }
        true
    })
}

fn rgba(c: [f32; 3]) -> Rgba {
    Rgba { r: c[0], g: c[1], b: c[2], a: 1.0 }
}

/// A number field that commits: live while dragged, one step at the end.
fn number(
    app: &mut App,
    ui: &mut Ui,
    label: &str,
    value: f64,
    range: std::ops::RangeInclusive<f64>,
    unit: &str,
    decimals: usize,
) -> Option<(f64, bool)> {
    let mut v = value;
    let r = inline::inline_number(ui, label, &mut v, range, unit, decimals);
    if r.drag_stopped() {
        let _ = app.session.execute(Command::SealHistory);
    }
    (r.changed() && (v - value).abs() > 1e-9).then_some((v, r.dragged()))
}

/// The Appearance panel.
pub fn panel(app: &mut App, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    crate::dock::fit_width(ui, 280.0);
    let now = ui.input(|i| i.time);
    let target = selection(app).and_then(|(layer, sel)| app.session.paths(&layer).get(sel[0]).cloned().map(|s| (s, sel.len())));
    let Some((spec, count)) = target else {
        ui.label(
            RichText::new("Select a shape on a vector layer (Select Shape, A) to see and stack its fills and strokes.")
                .font(theme::medium(12.0))
                .color(t.fg_muted),
        );
        return;
    };
    ui.horizontal(|ui| {
        if inline::chip(ui, "+ Fill", false).on_hover_text("Add a fill in the foreground colour, on top").clicked() {
            add(app, false, now);
        }
        if inline::chip(ui, "+ Stroke", false).on_hover_text("Add a 4 px stroke in the foreground colour, on top").clicked() {
            add(app, true, now);
        }
        ui.add_enabled_ui(can_expand(&spec), |ui| {
            if inline::chip(ui, "Expand", false).on_hover_text("Expand Appearance: one shape per fill and stroke").clicked() {
                expand(app, now);
            }
        });
    });
    if count > 1 {
        ui.label(
            RichText::new(format!(
                "{count} shapes selected: the first is listed, and each change applies to every shape that has that row."
            ))
            .font(theme::medium(11.5))
            .color(t.fg_faint),
        );
    }
    widgets::hairline(ui);
    let stack = stack_of(&spec);
    let last = stack.len() - 1;
    for (k, e) in stack.iter().enumerate().rev() {
        stack_row(app, ui, &spec, k, e, last, now);
    }
    widgets::hairline(ui);
    effects(app, ui, &spec, now);
    picker(app, ui, now);
}

fn stack_row(app: &mut App, ui: &mut Ui, spec: &PathSpec, k: usize, e: &AppearanceEntry, last: usize, now: f64) {
    let t = Tokens::get(ui.ctx());
    ui.horizontal(|ui| match paint(e) {
        None => {
            let fill = spec.fill.as_ref().map(|f| f.color);
            let stroke = spec.stroke.as_ref().map(|s| s.color);
            for c in [fill, stroke].into_iter().flatten() {
                widgets::swatch(ui, rgba(c), 16.0, false);
            }
            ui.label(RichText::new("Shape’s fill & stroke").font(theme::medium(12.0)).color(t.fg))
                .on_hover_text("The shape’s own fill and stroke (set in the options bar)");
        }
        Some((color, opacity)) => {
            let hidden = matches!(e, AppearanceEntry::Fill { hidden: true, .. } | AppearanceEntry::Stroke { hidden: true, .. });
            if inline::chip(ui, if hidden { "Show" } else { "Hide" }, hidden).clicked() {
                edit_stack(app, false, now, |st| {
                    at_index(st, k, e, |x| {
                        set_hidden(x, !hidden);
                        true
                    })
                });
            }
            let stroke = matches!(e, AppearanceEntry::Stroke { .. });
            let name = if stroke { "Stroke" } else { "Fill" };
            if widgets::swatch(ui, rgba(color), 18.0, false).on_hover_text(format!("{name} colour")).clicked() {
                app.appearance.pick = Some((Pick::Entry(k, stroke), Hsv::from_rgba(rgba(color))));
            }
            ui.label(RichText::new(name).font(theme::medium(12.0)).color(if hidden { t.fg_faint } else { t.fg }));
            if let AppearanceEntry::Stroke { stroke: s, .. } = e
                && let Some((w, live)) = number(app, ui, "", s.size, 0.0..=1000.0, " px", 2)
            {
                edit_stack(app, live, now, |st| {
                    at_index(st, k, e, |x| {
                        if let AppearanceEntry::Stroke { stroke, .. } = x {
                            stroke.size = w;
                        }
                        true
                    })
                });
            }
            let pct = f64::from((opacity * 100.0).round());
            if let Some((o, live)) = number(app, ui, "", pct, 0.0..=100.0, " %", 0) {
                let o = (o / 100.0) as f32;
                edit_stack(app, live, now, |st| {
                    at_index(st, k, e, |x| {
                        match x {
                            AppearanceEntry::Fill { fill, .. } => fill.opacity = o,
                            AppearanceEntry::Stroke { stroke, .. } => stroke.opacity = o,
                            AppearanceEntry::Base => {}
                        }
                        true
                    })
                });
            }
        }
    });
    if let AppearanceEntry::Stroke { stroke, .. } = e {
        head_row(app, ui, k, e, stroke, now);
    }
    ui.horizontal(|ui| {
        ui.add_enabled_ui(k < last, |ui| {
            if inline::chip(ui, "Up", false).on_hover_text("Move up (toward the front)").clicked() {
                move_entry(app, k, e, 1, now);
            }
        });
        ui.add_enabled_ui(k > 0, |ui| {
            if inline::chip(ui, "Down", false).on_hover_text("Move down (toward the back)").clicked() {
                move_entry(app, k, e, -1, now);
            }
        });
        ui.add_enabled_ui(!matches!(e, AppearanceEntry::Base), |ui| {
            if inline::chip(ui, "Delete", false).on_hover_text("Delete this fill or stroke").clicked() {
                edit_stack(app, false, now, |st| at_index(st, k, e, |_| false));
                app.appearance.pick = None;
            }
        });
    });
}

/// A stroke row's arrowheads; changing a kind keeps its size and offset.
fn head_row(app: &mut App, ui: &mut Ui, k: usize, e: &AppearanceEntry, s: &PathStroke, now: f64) {
    use onepaint_stroke::arrowheads::{ArrowHead, ArrowHeadKind};
    let names: Vec<&str> = std::iter::once("None").chain(ArrowHeadKind::ALL.iter().map(|k| k.label())).collect();
    ui.horizontal(|ui| {
        for (label, at_end, head) in [("Start", false, s.start_head), ("End", true, s.end_head)] {
            let at = head.and_then(|h| ArrowHeadKind::ALL.iter().position(|x| *x == h.kind)).map_or(0, |i| i + 1);
            let Some(i) = inline::dropdown(ui, label, &names, at, true) else { continue };
            let next = i.checked_sub(1).map(|i| ArrowHead { kind: ArrowHeadKind::ALL[i], ..head.unwrap_or_default() });
            edit_stack(app, false, now, |st| {
                at_index(st, k, e, |x| {
                    if let AppearanceEntry::Stroke { stroke, .. } = x {
                        *(if at_end { &mut stroke.end_head } else { &mut stroke.start_head }) = next;
                    }
                    true
                })
            });
        }
    });
}

/// A row for an effect from happypaint that onepaint keeps but can't draw. A
/// repeat's frame is not an effect to the user, so it gets none.
fn kept_effect(ui: &mut Ui, kind: &str) {
    let name = match kind {
        "repeat" => return,
        "puppet" => "Puppet Warp",
        _ => "Unknown effect",
    };
    let t = Tokens::get(ui.ctx());
    ui.label(RichText::new(format!("{name} (not shown here)")).font(theme::medium(12.0)).color(t.fg_faint))
        .on_hover_text("Made in happypaint. onepaint can’t draw it yet, but keeps it when you save.");
}

fn effects(app: &mut App, ui: &mut Ui, spec: &PathSpec, now: f64) {
    let t = Tokens::get(ui.ctx());
    let list = spec.effects.clone().unwrap_or_default();
    let has = |fx| list.iter().any(|e| fx_of(e) == Some(fx));
    ui.horizontal(|ui| {
        ui.label(RichText::new("Effects").font(theme::semibold(12.5)).color(t.fg));
        ui.add_enabled_ui(!has(Fx::Shadow), |ui| {
            if inline::chip(ui, "+ Shadow", false).on_hover_text("Add a drop shadow under the whole shape").clicked() {
                add_effect(app, Fx::Shadow, now);
            }
        });
        ui.add_enabled_ui(!has(Fx::Roughen), |ui| {
            if inline::chip(ui, "+ Roughen", false).on_hover_text("Add Roughen: a jagged or wobbly edge").clicked() {
                add_effect(app, Fx::Roughen, now);
            }
        });
    });
    for e in &list {
        let Some(fx) = fx_of(e) else {
            if let ShapeEffect::Other(o) = e {
                kept_effect(ui, o.get("kind").and_then(|k| k.as_str()).unwrap_or_default());
            }
            continue;
        };
        let hidden = match e {
            ShapeEffect::Shadow { hidden, .. } | ShapeEffect::Roughen { hidden, .. } => *hidden,
            ShapeEffect::Envelope(e) => e.hidden,
            ShapeEffect::Puppet(e) => e.hidden,
            ShapeEffect::Other(_) => continue,
        };
        ui.horizontal(|ui| {
            if inline::chip(ui, if hidden { "Show" } else { "Hide" }, hidden).clicked() {
                change_effect(app, fx, false, now, |x| {
                    match x {
                        ShapeEffect::Shadow { hidden, .. } | ShapeEffect::Roughen { hidden, .. } => *hidden = !*hidden,
                        ShapeEffect::Envelope(e) => e.hidden = !e.hidden,
                        ShapeEffect::Puppet(e) => e.hidden = !e.hidden,
                        ShapeEffect::Other(_) => {}
                    }
                    true
                });
            }
            if let ShapeEffect::Shadow { color, .. } = e
                && widgets::swatch(ui, rgba(*color), 18.0, false).on_hover_text("Shadow colour").clicked()
            {
                app.appearance.pick = Some((Pick::Shadow, Hsv::from_rgba(rgba(*color))));
            }
            let name = match e {
                ShapeEffect::Shadow { .. } => "Drop shadow".to_string(),
                ShapeEffect::Envelope(e) => match e.mode {
                    EnvelopeMode::Free => "Free distort".into(),
                    EnvelopeMode::Perspective => "Perspective distort".into(),
                    EnvelopeMode::Mesh => format!("Mesh distort {}×{}", e.rows, e.cols),
                },
                ShapeEffect::Puppet(e) => format!("Puppet warp, {} pin{}", e.pins.len(), if e.pins.len() == 1 { "" } else { "s" }),
                _ => "Roughen".into(),
            };
            ui.label(RichText::new(name).font(theme::medium(12.0)).color(if hidden { t.fg_faint } else { t.fg }));
            if let ShapeEffect::Roughen { smooth, .. } = e {
                let mut on = *smooth;
                if widgets::toggle(ui, &mut on, "Smooth").on_hover_text("Smooth: a wobbly edge instead of a jagged one").changed() {
                    change_effect(app, Fx::Roughen, false, now, |x| {
                        if let ShapeEffect::Roughen { smooth, .. } = x {
                            *smooth = on;
                        }
                        true
                    });
                }
                if inline::chip(ui, "New edge", false).on_hover_text("New random edge").clicked() {
                    let s = new_seed();
                    change_effect(app, Fx::Roughen, false, now, |x| {
                        if let ShapeEffect::Roughen { seed, .. } = x {
                            *seed = s;
                        }
                        true
                    });
                }
            }
            if inline::chip(ui, "Delete", false).on_hover_text("Delete effect").clicked() {
                change_effect(app, fx, false, now, |_| false);
            }
        });
        ui.horizontal_wrapped(|ui| match e {
            ShapeEffect::Shadow { dx, dy, blur, opacity, .. } => {
                type Set = fn(&mut ShapeEffect, f64);
                let fields: [(&str, f64, std::ops::RangeInclusive<f64>, &str, Set); 4] = [
                    ("X", *dx, -1000.0..=1000.0, " px", |x, v| {
                        if let ShapeEffect::Shadow { dx, .. } = x {
                            *dx = v
                        }
                    }),
                    ("Y", *dy, -1000.0..=1000.0, " px", |x, v| {
                        if let ShapeEffect::Shadow { dy, .. } = x {
                            *dy = v
                        }
                    }),
                    ("Blur", *blur, 0.0..=500.0, " px", |x, v| {
                        if let ShapeEffect::Shadow { blur, .. } = x {
                            *blur = v
                        }
                    }),
                    ("Opacity", f64::from((opacity * 100.0).round()), 0.0..=100.0, " %", |x, v| {
                        if let ShapeEffect::Shadow { opacity, .. } = x {
                            *opacity = (v / 100.0) as f32;
                        }
                    }),
                ];
                for (label, value, range, unit, set) in fields {
                    if let Some((v, live)) = number(app, ui, label, value, range, unit, 1) {
                        change_effect(app, Fx::Shadow, live, now, |x| {
                            set(x, v);
                            true
                        });
                    }
                }
            }
            ShapeEffect::Roughen { size, detail, .. } => {
                if let Some((v, live)) = number(app, ui, "Size", *size, 0.0..=500.0, " px", 1) {
                    change_effect(app, Fx::Roughen, live, now, |x| {
                        if let ShapeEffect::Roughen { size, .. } = x {
                            *size = v;
                        }
                        true
                    });
                }
                if let Some((v, live)) = number(app, ui, "Detail", *detail, 0.5..=100.0, " /100px", 1) {
                    change_effect(app, Fx::Roughen, live, now, |x| {
                        if let ShapeEffect::Roughen { detail, .. } = x {
                            *detail = v;
                        }
                        true
                    });
                }
            }
            ShapeEffect::Envelope(_) | ShapeEffect::Puppet(_) | ShapeEffect::Other(_) => {}
        });
    }
}

/// The open colour picker; Apply paints the colour (one step).
fn picker(app: &mut App, ui: &mut Ui, now: f64) {
    let Some((what, mut hsv)) = app.appearance.pick else { return };
    widgets::hairline(ui);
    widgets::color_picker(ui, &mut hsv, 160.0);
    let c = hsv.to_rgba();
    let rgb = [c.r, c.g, c.b];
    let mut done = false;
    ui.horizontal(|ui| {
        if widgets::primary_button(ui, "Apply", 64.0).clicked() {
            done = true;
            match what {
                Pick::Entry(k, is_stroke) => {
                    edit_stack(app, false, now, |st| match st.get_mut(k) {
                        Some(AppearanceEntry::Fill { fill, .. }) if !is_stroke => {
                            fill.color = rgb;
                            fill.gradient = None;
                            true
                        }
                        Some(AppearanceEntry::Stroke { stroke, .. }) if is_stroke => {
                            stroke.color = rgb;
                            true
                        }
                        _ => false,
                    });
                }
                Pick::Shadow => {
                    change_effect(app, Fx::Shadow, false, now, |x| {
                        if let ShapeEffect::Shadow { color, .. } = x {
                            *color = rgb;
                        }
                        true
                    });
                }
            }
        }
        if widgets::secondary_button(ui, "Cancel", 64.0).clicked() {
            done = true;
        }
    });
    app.appearance.pick = if done { None } else { Some((what, hsv)) };
}
