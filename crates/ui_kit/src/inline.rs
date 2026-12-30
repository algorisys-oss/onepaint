//! Compact controls for a one-line bar (the options row, spec 65): a
//! labelled slider with its value, a pressed/unpressed chip, and a
//! dropdown. Each names itself for screen readers and UI tests.

use crate::theme::{self, Tokens};
use egui::{Align2, Area, Id, Order, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

/// `Label ──○── 42`: a slider `width` wide between its label and value.
pub fn inline_slider(
    ui: &mut Ui,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    width: f32,
    fmt: impl Fn(f32) -> String,
) -> Response {
    let t = Tokens::get(ui.ctx());
    ui.label(egui::RichText::new(label).font(theme::medium(12.0)).color(t.fg_muted));
    let r = ui.scope(|ui| {
        ui.set_width(width);
        crate::widgets::slider(ui, value, range, None)
    });
    let r = r.inner;
    let v = *value as f64;
    r.widget_info(|| egui::WidgetInfo::slider(true, v, label));
    ui.label(egui::RichText::new(fmt(*value)).font(theme::mono(11.5)).color(t.fg));
    r
}

/// `Label [42 px]`: a number typed or dragged, kept in `range`, shown with
/// at most `decimals` places. Typed text may be arithmetic (`*2`, `50%`,
/// `120+16`; see [`crate::eval_expr`]), applied on Enter or when the field
/// loses focus; a drag changes it at once.
pub fn inline_number(
    ui: &mut Ui,
    label: &str,
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    suffix: &str,
    decimals: usize,
) -> Response {
    number_field(ui, label, value, range, suffix, decimals, None)
}

/// [`inline_number`] for several things at once: `None` (they differ) shows
/// "mixed", and any typed number, even `fallback`, counts as a change.
#[allow(clippy::too_many_arguments)]
pub fn inline_number_mixed(
    ui: &mut Ui,
    label: &str,
    value: &mut Option<f64>,
    fallback: f64,
    range: std::ops::RangeInclusive<f64>,
    suffix: &str,
    decimals: usize,
) -> Response {
    let Some(v) = value.as_mut() else {
        // Off the fallback by less than any decimal shown, so typing it differs.
        const OFF: f64 = 1e-7;
        let mut v = if fallback > *range.start() { fallback - OFF } else { fallback + OFF };
        let r = field(ui, label, &mut v, range, suffix, decimals, None, true);
        if r.changed() {
            *value = Some((v * 1e6).round() / 1e6);
        }
        return r;
    };
    number_field(ui, label, v, range, suffix, decimals, None)
}

/// `Label [12.5 mm]`: a length kept in document px and shown in a display
/// unit (`unit`, `px_per` px each). A typed number may name another unit
/// (`10mm`, `2in`, `72pt + 10mm`): `factor` gives how many `unit`s one of it
/// is, `None` for a name that is no unit.
#[allow(clippy::too_many_arguments)]
pub fn inline_length(
    ui: &mut Ui,
    label: &str,
    value_px: &mut f64,
    range_px: std::ops::RangeInclusive<f64>,
    unit: &str,
    px_per: f64,
    decimals: usize,
    factor: &dyn Fn(&str) -> Option<f64>,
) -> Response {
    let k = if px_per > 0.0 && px_per.is_finite() { px_per } else { 1.0 };
    let mut v = *value_px / k;
    let range = range_px.start() / k..=range_px.end() / k;
    let r = number_field(ui, label, &mut v, range, &format!(" {unit}"), decimals, Some(factor));
    if r.changed() {
        *value_px = v * k;
    }
    r
}

fn number_field(
    ui: &mut Ui,
    label: &str,
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    suffix: &str,
    decimals: usize,
    units: Option<crate::eval_expr::UnitFactor<'_>>,
) -> Response {
    field(ui, label, value, range, suffix, decimals, units, false)
}

#[allow(clippy::too_many_arguments)]
fn field(
    ui: &mut Ui,
    label: &str,
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    suffix: &str,
    decimals: usize,
    units: Option<crate::eval_expr::UnitFactor<'_>>,
    mixed: bool,
) -> Response {
    let t = Tokens::get(ui.ctx());
    let l = ui.label(egui::RichText::new(label).font(theme::medium(12.0)).color(t.fg_muted));
    // The base for `*2` and `50%` is the value when typing began: egui
    // parses the text again on the frame after Enter, and a relative
    // expression must give the same answer then.
    let id = ui.next_auto_id();
    let key = id.with("eval-base");
    let focused = ui.memory(|m| m.has_focus(id));
    let was = ui.data(|d| d.get_temp::<bool>(id.with("eval-focus"))).unwrap_or(false);
    ui.data_mut(|d| d.insert_temp(id.with("eval-focus"), focused));
    let editing = focused || was;
    let base = if editing { ui.data(|d| d.get_temp::<f64>(key)).unwrap_or(*value) } else { *value };
    if !editing {
        ui.data_mut(|d| d.insert_temp(key, base));
    }
    let unit = suffix.trim().to_string();
    let parse = move |s: &str| {
        let s = s.trim();
        // The field's own suffix as egui shows it; a unit-aware field reads
        // any unit itself.
        let s = if unit.is_empty() || units.is_some() { s } else { s.strip_suffix(unit.as_str()).unwrap_or(s) };
        crate::eval_expr::evaluate_with_units(s, base, units)
    };
    let mut drag = egui::DragValue::new(value)
        .range(range)
        .suffix(if mixed { "" } else { suffix })
        .max_decimals(decimals)
        .speed(1.0)
        .custom_parser(parse)
        .update_while_editing(false);
    if mixed {
        drag = drag.custom_formatter(|_, _| "mixed".into());
    }
    ui.add(drag).labelled_by(l.id)
}

/// A chip that reads pressed when `on`; the caller flips it on click.
pub fn chip(ui: &mut Ui, label: &str, on: bool) -> Response {
    let t = Tokens::get(ui.ctx());
    let galley = ui.painter().layout_no_wrap(label.to_string(), theme::medium(12.0), t.fg);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 16.0, 24.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, on, label));
    let (fill, fg) = if on {
        (t.accent_soft, t.accent)
    } else if resp.hovered() {
        (t.hover, t.fg)
    } else {
        (egui::Color32::TRANSPARENT, t.fg_muted)
    };
    ui.painter().rect(rect, t.radius_sm, fill, Stroke::new(1.0, if on { t.accent } else { t.border }), StrokeKind::Inside);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, fg);
    resp
}

/// A chip that opens something (a popover): its label and a chevron.
pub fn menu_chip(ui: &mut Ui, label: &str, open: bool) -> Response {
    let t = Tokens::get(ui.ctx());
    let galley = ui.painter().layout_no_wrap(label.to_string(), theme::medium(12.0), t.fg);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 30.0, 24.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let fill = if open {
        t.accent_soft
    } else if resp.hovered() {
        t.hover
    } else {
        egui::Color32::TRANSPARENT
    };
    ui.painter().rect(rect, t.radius_sm, fill, Stroke::new(1.0, if open { t.accent } else { t.border }), StrokeKind::Inside);
    ui.painter().galley(pos2(rect.left() + 8.0, rect.center().y - galley.size().y / 2.0), galley, if open { t.accent } else { t.fg });
    crate::icons::paint(
        ui,
        Rect::from_center_size(pos2(rect.right() - 12.0, rect.center().y), vec2(12.0, 12.0)),
        "chevron-down",
        12.0,
        t.fg_muted,
    );
    resp
}

/// A dropdown showing `options[selected]`; returns the option picked.
/// `label` names it (and shows before it when `show_label`).
pub fn dropdown(ui: &mut Ui, label: &str, options: &[&str], selected: usize, show_label: bool) -> Option<usize> {
    let shown = options.get(selected).copied().unwrap_or("");
    dropdown_shown(ui, label, shown, options, Some(selected), show_label)
}

/// [`dropdown`] showing `shown` (a readout, like a zoom menu's percent).
pub fn dropdown_shown(ui: &mut Ui, label: &str, shown: &str, options: &[&str], selected: Option<usize>, show_label: bool) -> Option<usize> {
    dropdown_impl(ui, label, shown, options, selected, show_label, false)
}

/// A compact button sized to `shown` (Arrange, Path ▾, Fill FG): the list
/// opens as wide as its longest item, `selected` marked.
pub fn menu_dropdown(ui: &mut Ui, shown: &str, options: &[&str], selected: Option<usize>) -> Option<usize> {
    dropdown_impl(ui, shown, shown, options, selected, false, true)
}

fn dropdown_impl(
    ui: &mut Ui,
    label: &str,
    shown: &str,
    options: &[&str],
    selected: Option<usize>,
    show_label: bool,
    compact: bool,
) -> Option<usize> {
    let t = Tokens::get(ui.ctx());
    if show_label {
        ui.label(egui::RichText::new(label).font(theme::medium(12.0)).color(t.fg_muted));
    }
    let current = shown;
    let measure = |o: &str| ui.painter().layout_no_wrap(o.to_string(), theme::medium(12.0), t.fg).size().x;
    let widest = options.iter().chain(std::iter::once(&shown)).map(|o| measure(o)).fold(0.0, f32::max);
    let button = if compact { measure(shown) } else { widest };
    let (rect, resp) = ui.allocate_exact_size(vec2(button + 34.0, 24.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, label));
    let clicked = resp.clicked();
    ui.painter().rect(rect, t.radius_sm, if resp.hovered() { t.hover } else { t.field }, Stroke::new(1.0, t.border), StrokeKind::Inside);
    ui.painter().text(pos2(rect.left() + 8.0, rect.center().y), Align2::LEFT_CENTER, current, theme::medium(12.0), t.fg);
    crate::icons::paint(
        ui,
        Rect::from_center_size(pos2(rect.right() - 12.0, rect.center().y), vec2(12.0, 12.0)),
        "chevron-down",
        12.0,
        t.fg_muted,
    );
    option_list(ui, resp.id.with("open"), rect, clicked, options, selected, widest)
}

/// An icon button that opens a list of options; returns the one picked.
pub fn icon_menu(ui: &mut Ui, icon: &str, size: f32, label: &str, tooltip: &str, options: &[&str]) -> Option<usize> {
    let t = Tokens::get(ui.ctx());
    let r = crate::icons::sized_button(ui, icon, size, (size * 0.55).round(), false, label, tooltip);
    let widest = options.iter().map(|o| ui.painter().layout_no_wrap(o.to_string(), theme::medium(12.0), t.fg).size().x).fold(0.0, f32::max);
    option_list(ui, r.id.with("open"), r.rect, r.clicked(), options, None, widest)
}

/// The list under a dropdown's button at `rect`, while it is open.
fn option_list(ui: &mut Ui, id: Id, rect: Rect, toggled: bool, options: &[&str], selected: Option<usize>, widest: f32) -> Option<usize> {
    let t = Tokens::get(ui.ctx());
    let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    if toggled {
        open = !open;
    }
    let mut picked = None;
    if open {
        // A list taller than the window scrolls (happypaint v0.252.11: the
        // Path ▾ menu's last items were cut off on a 900 px screen).
        let room = (ui.ctx().content_rect().bottom() - rect.bottom() - 20.0).max(26.0 * 4.0);
        // Without a height of its own an Area stops at egui's default, 400 px.
        let area = Area::new(Id::new(("dropdown", id))).order(Order::Foreground).default_height(room + 10.0);
        let list = area.fixed_pos(rect.left_bottom() + vec2(0.0, 4.0)).show(ui.ctx(), |ui| {
            crate::widgets::popover_frame(ui).inner_margin(egui::Margin::same(4)).show(ui, |ui| {
                egui::ScrollArea::vertical().id_salt(("dropdown-scroll", id)).max_height(room).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (i, o) in options.iter().enumerate() {
                        let (r, row) = ui.allocate_exact_size(vec2(rect.width().max(widest + 24.0), 26.0), Sense::click());
                        row.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, Some(i) == selected, *o));
                        if row.hovered() || Some(i) == selected {
                            ui.painter().rect_filled(r, t.radius_sm, if row.hovered() { t.hover } else { t.accent_soft });
                        }
                        ui.painter().text(pos2(r.left() + 8.0, r.center().y), Align2::LEFT_CENTER, *o, theme::medium(12.0), t.fg);
                        if row.clicked() {
                            picked = Some(i);
                        }
                    }
                });
            });
        });
        // A click anywhere else closes it.
        let press = ui.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten());
        if picked.is_some() || press.is_some_and(|p| !list.response.rect.contains(p) && !rect.contains(p)) {
            open = false;
        }
    }
    ui.data_mut(|d| d.insert_temp(id, open));
    picked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemeKind;

    /// A long list uses the room under its button, and scrolls past that.
    #[test]
    fn a_long_list_fills_the_window() {
        let names: Vec<String> = (0..45).map(|i| format!("Row {i}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let shown = |height: f32| {
            let ctx = egui::Context::default();
            theme::install_fonts(&ctx);
            theme::apply(&ctx, ThemeKind::Dark);
            for _ in 0..4 {
                let input =
                    egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(800.0, height))), ..Default::default() };
                let mut full = ctx.run_ui(input, |ui| {
                    let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(80.0, 24.0));
                    ui.data_mut(|d| d.insert_temp(Id::new("long"), true));
                    option_list(ui, Id::new("long"), rect, false, &names, None, 60.0);
                });
                full.textures_delta.clear();
            }
            let area = Id::new(("dropdown", Id::new("long")));
            ctx.memory(|m| m.area_rect(area)).unwrap()
        };
        let (short, tall) = (shown(700.0), shown(1400.0));
        assert!(short.height() > 600.0 && short.bottom() <= 700.0, "{short:?}");
        assert!(tall.height() >= 45.0 * 26.0 && tall.bottom() <= 1400.0, "{tall:?}");
    }

    /// One frame of `inline_number` on `v` in `kind`: the label's colour and the value after.
    fn number(kind: ThemeKind, v: f64) -> (egui::Color32, Tokens, f64) {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        theme::apply(&ctx, kind);
        let mut v = v;
        let mut full = ctx.run_ui(egui::RawInput::default(), |ui| {
            inline_number(ui, "Feather", &mut v, 0.0..=1000.0, " px", 0);
        });
        full.textures_delta.clear();
        let mut label = None;
        for c in full.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "Feather" => {
                let laid = t.galley.job.sections[0].format.color;
                Some(if laid == egui::Color32::PLACEHOLDER { t.fallback_color } else { laid })
            }
            _ => None,
        }) {
            label = Some(c);
        }
        (label.unwrap_or(egui::Color32::TRANSPARENT), Tokens::get(&ctx), v)
    }

    #[test]
    fn a_menu_dropdown_is_as_wide_as_its_label_in_both_themes() {
        for kind in [ThemeKind::Dark, ThemeKind::Light] {
            let ctx = egui::Context::default();
            theme::install_fonts(&ctx);
            theme::apply(&ctx, kind);
            let (mut menu_w, mut wide_w) = (0.0, 0.0);
            let mut full = ctx.run_ui(egui::RawInput::default(), |ui| {
                let opts = ["Bring to front", "Send to back"];
                let a = ui.horizontal(|ui| menu_dropdown(ui, "Arrange", &opts, None)).response.rect.width();
                let b = ui.horizontal(|ui| dropdown_shown(ui, "Arrange", "Arrange", &opts, None, false)).response.rect.width();
                (menu_w, wide_w) = (a, b);
            });
            full.textures_delta.clear();
            assert!(menu_w < wide_w, "{kind:?}: {menu_w} vs {wide_w}");
            let t = Tokens::get(&ctx);
            let text = full.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(x) if x.galley.text() == "Arrange" => Some(x.fallback_color),
                _ => None,
            });
            assert_eq!(text, Some(t.fg), "{kind:?}");
        }
    }

    #[test]
    fn a_number_field_follows_the_theme_and_keeps_its_value() {
        for kind in [ThemeKind::Dark, ThemeKind::Light] {
            let (c, t, v) = number(kind, 12.0);
            assert_eq!(c, t.fg_muted, "{kind:?}: label");
            assert_eq!(v, 12.0);
        }
    }
}
