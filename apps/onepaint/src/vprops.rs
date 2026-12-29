//! The Properties panel's vector section (happypaint v0.260.0,
//! `vector-properties.tsx`): it follows the shapes picked with Select Shape
//! on the active vector layer. Typed position, size and turn about the
//! reference point, opacity and blend, fill, stroke, corners, connector and
//! symbol details, and the operations the task bar has no room for. Each
//! edit is one undo step; a dragged number is one from press to release.

use crate::App;
use crate::vselect::commit;
use egui::{Response, RichText, Ui};
use onepaint_engine::Command;
use onepaint_engine::vector::gradient::{FillKind, fill_kind_of};
use onepaint_engine::vector::select::{Box2, geometry_box};
use onepaint_engine::vector::shape_fields::{SHAPE_FIELD_MIN, ShapeField, read_shape_field, shape_field_map};
use onepaint_engine::vector::transform_again::{AgainStep, is_identity_map};
use onepaint_engine::vector::widths::WidthProfile;
use onepaint_licence::features::Feature;
use onepaint_stroke::bezier::{Affine, PathSpec, ShapeBlend, StrokeKind};
use onepaint_stroke::corners::{CornerRef, all_corners, set_corner_radius};
use onepaint_ui_kit::inline::{dropdown_shown, inline_length, inline_number, inline_number_mixed, menu_dropdown};
use onepaint_ui_kit::{Tokens, theme, widgets};

/// The blend modes in the layer menu's order.
const BLENDS: [ShapeBlend; 16] = [
    ShapeBlend::Normal,
    ShapeBlend::Darken,
    ShapeBlend::Multiply,
    ShapeBlend::ColorBurn,
    ShapeBlend::Lighten,
    ShapeBlend::Screen,
    ShapeBlend::ColorDodge,
    ShapeBlend::Overlay,
    ShapeBlend::SoftLight,
    ShapeBlend::HardLight,
    ShapeBlend::Difference,
    ShapeBlend::Exclusion,
    ShapeBlend::Hue,
    ShapeBlend::Saturation,
    ShapeBlend::Color,
    ShapeBlend::Luminosity,
];

/// What every item gives, or `None` when they differ.
fn shared<T: PartialEq>(mut all: impl Iterator<Item = T>) -> Option<T> {
    let first = all.next()?;
    all.all(|v| v == first).then_some(first)
}

/// The selected shapes on the active vector layer.
fn picked(app: &App) -> Vec<PathSpec> {
    let id = app.session.active();
    if app.canvas.vector.layer() != Some(id) {
        return Vec::new();
    }
    let specs = app.session.paths(id);
    app.canvas.vector.sel.iter().filter_map(|&i| specs.get(i).cloned()).collect()
}

/// Change every selected shape. `r` is the control: while it is dragged the
/// frames coalesce, and letting go ends the step.
fn change(app: &mut App, r: Option<&Response>, f: impl Fn(usize, &PathSpec) -> PathSpec) {
    let now = r.map_or(0.0, |r| r.ctx.input(|i| i.time));
    let Some(id) = crate::vops::editable_or_say(app, now) else { return };
    let specs = app.session.paths(&id);
    let sel = app.canvas.vector.sel.clone();
    let next: Vec<PathSpec> = specs.iter().enumerate().map(|(i, s)| if sel.contains(&i) { f(i, s) } else { s.clone() }).collect();
    if next != specs {
        commit(&mut app.session, &id, next, r.is_some_and(Response::dragged));
    }
}

pub fn seal(app: &mut App, r: &Response) {
    if r.drag_stopped() {
        let _ = app.session.execute(Command::SealHistory);
    }
}

/// Opacity and blend of whole shapes; 100 % and Normal leave the file.
pub fn set_look(app: &mut App, r: Option<&Response>, opacity: Option<f64>, blend: Option<ShapeBlend>) {
    change(app, r, |_, s| {
        let mut out = s.clone();
        if let Some(o) = opacity {
            out.opacity = Some(o.clamp(0.0, 1.0)).filter(|o| *o < 1.0);
        }
        if let Some(b) = blend {
            out.blend = Some(b).filter(|b| *b != ShapeBlend::Normal);
        }
        out
    });
}

/// Map the selected shapes by `m`; Transform Again repeats a typed one.
fn transform(app: &mut App, r: &Response, m: &Affine, bx: Box2) {
    if is_identity_map(m) {
        return;
    }
    change(app, Some(r), |_, s| onepaint_stroke::bezier::affine(s, m));
    if !r.dragged() {
        app.canvas.vector.again = Some(AgainStep::Map { map: *m, bx, copy: false });
    }
}

fn section(ui: &mut Ui, title: &str) {
    ui.add_space(6.0);
    widgets::section_label(ui, title);
}

pub fn panel(app: &mut App, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    crate::dock::fit_width(ui, 280.0);
    let specs = picked(app);
    let head = match specs.len() {
        0 => "No shapes selected".to_string(),
        1 => "1 shape selected".into(),
        n => format!("{n} shapes selected"),
    };
    ui.label(RichText::new(head).font(theme::semibold(13.0)).color(t.fg));
    if specs.is_empty() {
        let hint = "Pick shapes with Select Shape (V) to edit them here: position and size, fill, stroke, corners.";
        ui.label(RichText::new(hint).color(t.fg_muted));
        return;
    }
    let now = ui.input(|i| i.time);
    section(ui, "Transform");
    transform_fields(app, ui, &specs);
    section(ui, "Opacity & blend");
    look(app, ui, &specs);
    section(ui, "Fill");
    fill(app, ui, &specs);
    section(ui, "Stroke");
    crate::vstyle::stroke_panel(app, ui);
    if specs.iter().any(|s| s.stroke.as_ref().is_some_and(|s| s.kind == Some(StrokeKind::Plain))) {
        let names: Vec<&str> = WidthProfile::ALL.iter().map(|p| p.label()).collect();
        if let Some(i) = menu_dropdown(ui, "Width profile…", &names, None) {
            crate::vwidth::apply_profile(app, WidthProfile::ALL[i], now);
        }
    }
    corners(app, ui, &specs);
    if specs.iter().any(|s| s.connector.is_some()) {
        section(ui, "Connector");
        ui.horizontal_wrapped(|ui| crate::connector_ui::bar(app, ui));
    }
    if let Some(link) = specs.iter().find_map(|s| s.symbol.clone()) {
        section(ui, "Symbol");
        ui.horizontal(|ui| {
            ui.label(&link.name);
            if widgets::secondary_button(ui, "Edit", 0.0).clicked() && app.require(Feature::VectorSymbols) {
                crate::symbols_ui::edit(app, &link.id, now);
            }
            if widgets::secondary_button(ui, "Break link", 0.0).clicked() {
                crate::symbols_ui::run(app, crate::symbols_ui::MenuAction::BreakLink, now);
            }
        });
    }
    section(ui, "Operations");
    operations(app, ui, now);
}

fn transform_fields(app: &mut App, ui: &mut Ui, specs: &[PathSpec]) {
    let Some(b) = geometry_box(specs) else { return };
    let at = app.settings.transform_ref.sane();
    let (unit, k, dec) = crate::align_ui::length_unit(app);
    let dpi = app.session.doc().dpi;
    let factor = |name: &str| onepaint_stroke::guide_lines::unit_factor(name, &unit, dpi);
    let mut typed: Option<(ShapeField, f64, Response)> = None;
    let mut stopped: Vec<Response> = Vec::new();
    let far = -1.0e6..=1.0e6;
    let mut length = |ui: &mut Ui, key, label: &str, tip: &str, range: std::ops::RangeInclusive<f64>| {
        let mut v = read_shape_field(b, at.frac(), key);
        let tip = format!("{tip}, in {unit} (View ▸ Units) · type 10mm, 2in, 12pt to use another · arithmetic works: *2, 50%, 120+16");
        let r = inline_length(ui, label, &mut v, range, &unit, k, dec, &factor).on_hover_text(tip);
        if r.changed() {
            typed = Some((key, v, r.clone()));
        }
        stopped.push(r);
    };
    ui.horizontal(|ui| {
        let mut sel = [at.col, at.row];
        if widgets::ref_point_picker(ui, &mut sel) {
            app.settings.transform_ref = onepaint_engine::transform_numeric::RefPoint { col: sel[0], row: sel[1] };
            app.settings.save();
        }
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                length(ui, ShapeField::X, "X", "Horizontal position of the reference point", far.clone());
                length(ui, ShapeField::Y, "Y", "Vertical position of the reference point", far.clone());
            });
            ui.horizontal(|ui| {
                length(ui, ShapeField::W, "W", "Width of the selection", SHAPE_FIELD_MIN..=1.0e6);
                length(ui, ShapeField::H, "H", "Height of the selection", SHAPE_FIELD_MIN..=1.0e6);
            });
        });
    });
    ui.horizontal(|ui| {
        let mut turn = 0.0;
        let tip = "Turn the selection by this many degrees (clockwise) about the reference point; it reads 0 again after";
        let r = inline_number(ui, "Turn", &mut turn, -360.0..=360.0, "°", 1).on_hover_text(tip);
        if r.changed() {
            typed = Some((ShapeField::Angle, turn, r.clone()));
        }
        stopped.push(r);
        let tip = "A typed W changes H by the same factor, and the other way round (shared with the Move tool)";
        widgets::toggle(ui, &mut app.xform_link_aspect, "Keep proportions").on_hover_text(tip);
    });
    if let Some((key, v, r)) = typed
        && let Some(m) = shape_field_map(b, at.frac(), key, v, app.xform_link_aspect)
    {
        transform(app, &r, &m, b);
    }
    for r in stopped {
        seal(app, &r);
    }
}

fn look(app: &mut App, ui: &mut Ui, specs: &[PathSpec]) {
    let opacity = shared(specs.iter().map(|s| (s.look_opacity() * 100.0).round()));
    ui.horizontal(|ui| {
        let mut v = opacity.unwrap_or(100.0) as f32;
        let r = ui
            .scope(|ui| {
                ui.set_width((ui.available_width() - 120.0).clamp(60.0, 160.0));
                widgets::slider(ui, &mut v, 0.0..=100.0, None)
            })
            .inner;
        if r.changed() {
            set_look(app, Some(&r), Some(f64::from(v.round()) / 100.0), None);
        }
        seal(app, &r);
        let mut typed = opacity;
        let tip = "Opacity of the whole shape: fill, strokes and arrowheads fade together (no darker overlap) · arithmetic works";
        let r = inline_number_mixed(ui, "Opacity", &mut typed, 100.0, 0.0..=100.0, "%", 0).on_hover_text(tip);
        if let Some(v) = typed.filter(|_| r.changed()) {
            set_look(app, Some(&r), Some(v / 100.0), None);
        }
        seal(app, &r);
    });
    let blend = shared(specs.iter().map(|s| s.blend.unwrap_or_default()));
    let names = BLENDS.map(ShapeBlend::label);
    let at = blend.and_then(|b| BLENDS.iter().position(|x| *x == b));
    ui.horizontal(|ui| {
        if let Some(i) = dropdown_shown(ui, "Blend", at.map_or("Mixed", |i| names[i]), &names, at, true) {
            set_look(app, None, None, Some(BLENDS[i]));
        }
    });
}

fn fill(app: &mut App, ui: &mut Ui, specs: &[PathSpec]) {
    const KINDS: [FillKind; 4] = [FillKind::None, FillKind::Solid, FillKind::Linear, FillKind::Radial];
    const NAMES: [&str; 4] = ["None", "Solid", "Linear gradient", "Radial gradient"];
    let at = shared(specs.iter().map(fill_kind_of)).and_then(|k| KINDS.iter().position(|x| *x == k));
    ui.horizontal(|ui| {
        if let Some(i) = dropdown_shown(ui, "Kind", at.map_or("Mixed", |i| NAMES[i]), &NAMES, at, false) {
            crate::vops::set_fill_kind(app, KINDS[i]);
        }
        let tip = "Stroke in the foreground colour; a filled shape's fill in the Fill FG / BG swatch";
        if widgets::secondary_button(ui, "Recolour", 0.0).on_hover_text(tip).clicked() {
            crate::vselect::recolor(app);
        }
    });
}

/// The corners a radius applies to: the picked points while editing points,
/// else every corner of the shape.
fn corner_refs(app: &App, s: &PathSpec) -> Vec<CornerRef> {
    let v = &app.canvas.vector;
    let mut all = all_corners(s);
    if v.nodes && !v.anchors.is_empty() {
        all.retain(|c| v.anchors.iter().any(|a| a.sub == c.sub && a.anchor == c.anchor));
    }
    all
}

fn corners(app: &mut App, ui: &mut Ui, specs: &[PathSpec]) {
    let refs: Vec<Vec<CornerRef>> = specs.iter().map(|s| if s.connector.is_some() { Vec::new() } else { corner_refs(app, s) }).collect();
    let n: usize = refs.iter().map(Vec::len).sum();
    if n == 0 {
        return;
    }
    let radius = |s: &PathSpec, c: &CornerRef| (s.subpaths[c.sub].anchors[c.anchor].radius.unwrap_or(0.0) * 100.0).round() / 100.0;
    let mut v = shared(specs.iter().zip(&refs).flat_map(|(s, rs)| rs.iter().map(move |c| radius(s, c))));
    section(ui, "Corners");
    ui.horizontal(|ui| {
        let tip = "Round every corner of the selection: a radius in pixels (0 = sharp)";
        let r = inline_number_mixed(ui, "Radius", &mut v, 0.0, 0.0..=1.0e5, "px", 2).on_hover_text(tip);
        ui.label(RichText::new(format!("{n} corner{}", if n == 1 { "" } else { "s" })).color(Tokens::get(ui.ctx()).fg_muted));
        if let Some(px) = v.filter(|_| r.changed()) {
            let by_index: Vec<(usize, Vec<CornerRef>)> = app.canvas.vector.sel.iter().copied().zip(refs).collect();
            change(app, Some(&r), |i, s| {
                let mine = by_index.iter().find(|(k, _)| *k == i).map_or(&[][..], |(_, rs)| rs);
                set_corner_radius(s, mine, px).unwrap_or_else(|| s.clone())
            });
        }
        seal(app, &r);
    });
}

fn operations(app: &mut App, ui: &mut Ui, now: f64) {
    use crate::vops;
    type Op = (&'static str, fn(&mut App, f64));
    const OPS: [Op; 10] = [
        ("Offset…", |a, _| vops::ask_offset(a)),
        ("Outline stroke", vops::outline_stroke),
        ("Simplify…", |a, _| vops::ask_amount(a, vops::Amount::Simplify)),
        ("Round corners…", |a, _| vops::ask_amount(a, vops::Amount::Round)),
        ("Release clip", vops::release_clip),
        ("Release compound", vops::release_compound_path),
        ("Transform each…", crate::each_ui::begin),
        ("Transform again", |a, now| {
            crate::vagain::transform_again(a, now);
        }),
        ("Recolour artwork…", crate::recolor_ui::begin),
        ("Appearance…", |a, _| crate::appearance_ui::open(a)),
    ];
    ui.horizontal_wrapped(|ui| {
        for (label, run) in OPS {
            if widgets::secondary_button(ui, label, 0.0).clicked() {
                run(app, now);
            }
        }
        vops::path_menu(app, ui);
    });
}
