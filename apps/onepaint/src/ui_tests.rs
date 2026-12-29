//! UI tests for the tool bar, docks and panels (real pointer events
//! through egui_kittest).

use crate::layout::{DockSide, Orientation, PanelId, Placement};
use crate::{App, Popover, dock, toolbar};
use egui::{Event, PointerButton, Pos2, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use onepaint_engine::{Command, Tool};

fn harness_sized(w: f32, h: f32) -> Harness<'static, App> {
    Harness::builder().with_size(vec2(w, h)).with_max_steps(400).build_eframe(|cc| App::new(cc, None))
}

pub(crate) fn harness() -> Harness<'static, App> {
    harness_sized(1200.0, 800.0)
}

pub(crate) fn press(h: &mut Harness<'_, App>, p: Pos2, pressed: bool, modifiers: egui::Modifiers) {
    h.event(Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers });
    h.step();
}

pub(crate) fn drag(h: &mut Harness<'_, App>, from: Pos2, to: Pos2) {
    h.event(Event::PointerMoved(from));
    h.step();
    press(h, from, true, Default::default());
    for i in 1..=12 {
        h.event(Event::PointerMoved(from + (to - from) * (i as f32 / 12.0)));
        h.step();
    }
    press(h, to, false, Default::default());
    h.run();
}

pub(crate) fn click_with(h: &mut Harness<'_, App>, p: Pos2, modifiers: egui::Modifiers) {
    h.event(Event::PointerMoved(p));
    h.step();
    for pressed in [true, false] {
        h.event_modifiers(Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers }, modifiers);
        h.step();
    }
    h.run();
}

fn double_click(h: &mut Harness<'_, App>, p: Pos2) {
    h.event(Event::PointerMoved(p));
    h.step();
    for _ in 0..2 {
        for pressed in [true, false] {
            h.event(Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Default::default() });
            h.step();
        }
    }
    h.run();
}

/// The tool bar's Layers button (the docked panel's title is "Layers" too).
fn layers_button(h: &Harness<'_, App>) -> egui::Rect {
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Layers").rect()
}

#[test]
fn every_tool_is_reachable_from_the_tool_bar() {
    let mut h = harness();
    h.run();
    for (tool, label) in toolbar::tool_buttons() {
        if tool == Tool::Zoom {
            // In the Navigate group, which shows Pan until then.
            h.get_by_label("Pan (Navigate tools)").click();
            h.run();
            h.get_by_label("Pan (Navigate tools)").click();
            h.run();
            h.get_by_label("Zoom tool").click();
        } else if tool == Tool::Hand {
            h.get_by_label("Pan (Navigate tools)").click();
        } else {
            h.get_by_label(label).click();
        }
        h.run();
        assert_eq!(h.state().session.tool(), tool, "{label}");
        // Leave Move so its transform doesn't linger between tools.
        h.state_mut().set_tool(Tool::Brush);
        h.run();
    }
    assert!(toolbar::NO_BUTTON.is_empty(), "every tool has its own button (spec 65)");
}

#[test]
fn the_pan_button_pans_without_painting() {
    let mut h = harness();
    h.run();
    h.get_by_label(toolbar::PAN_LABEL).click();
    h.run();
    let (n, before) = (h.state().session.history_len(), h.state().canvas.view);
    drag(&mut h, pos2(600.0, 400.0), pos2(500.0, 350.0));
    assert_eq!(h.state().session.history_len(), n, "no paint");
    assert_ne!(h.state().canvas.view, before, "the view moved");
}

#[test]
fn dragging_the_layers_popover_to_the_edge_docks_it() {
    let mut h = harness();
    // Layers docks by default (spec 65): start it from its popover.
    h.state_mut().layout.set_placement(PanelId::Layers, Placement::Home, None);
    h.state_mut().layout.set_open(PanelId::Layers, false);
    h.run();
    h.get_by_label("Layers").click();
    h.run();
    assert_eq!(h.state().popover, Some(Popover::Layers));
    let grip = h.get_by_label("Drag Layers").rect().center();
    drag(&mut h, grip, pos2(1190.0, 400.0));
    let app = h.state();
    assert_eq!(app.popover, None);
    assert_eq!(app.layout.placement(PanelId::Layers), Placement::Dock { side: DockSide::Right });
    assert!(dock::panel_open(app, PanelId::Layers));
    // The canvas makes room for the dock.
    assert!(app.canvas.stage.right() <= 1200.0 - crate::layout::DOCK_MIN_W + 0.5, "{:?}", app.canvas.stage);
    // The toolbar button now opens and closes the docked panel.
    let b = layers_button(&h).center();
    click_with(&mut h, b, Default::default());
    assert!(!dock::panel_open(h.state(), PanelId::Layers));
    assert_eq!(h.state().popover, None);
    // (The bar follows the dock's edge, so find it again.)
    let b = layers_button(&h).center();
    click_with(&mut h, b, Default::default());
    assert!(dock::panel_open(h.state(), PanelId::Layers));
    // Its header drags it back out to float.
    let head = h.get_by_label("Close Layers").rect().center() - vec2(150.0, 0.0);
    drag(&mut h, head, pos2(600.0, 300.0));
    assert!(matches!(h.state().layout.placement(PanelId::Layers), Placement::Float { .. }));
}

#[test]
fn the_tool_bar_docks_as_a_rail_and_flips() {
    // A real frame rate, so two clicks count as a double-click.
    let mut h = Harness::builder()
        .with_size(vec2(1200.0, 800.0))
        .with_step_dt(1.0 / 60.0)
        .with_max_steps(400)
        .build_eframe(|cc| App::new(cc, None));
    h.run();
    // A rail on the left by default (spec 65), taking room from the canvas.
    let app = h.state();
    assert_eq!(app.layout.tools_dock, Some(DockSide::Left));
    assert!(app.canvas.stage.left() >= toolbar::rail_width(app), "{:?}", app.canvas.stage);
    h.get_by_label("Eraser (E)").click();
    h.run();
    assert_eq!(h.state().session.tool(), Tool::Eraser);
    // Pull it off: it floats, vertical; a double-click flips it.
    let grip = h.get_by_label(toolbar::GRIP_LABEL).rect().center();
    drag(&mut h, grip, pos2(600.0, 300.0));
    assert_eq!(h.state().layout.tools_dock, None);
    assert_eq!(h.state().layout.toolbar.orientation, Orientation::Vertical);
    // Let the drag's release age out of the double-click window first.
    for _ in 0..40 {
        h.step();
    }
    let grip = h.get_by_label(toolbar::GRIP_LABEL).rect().center();
    double_click(&mut h, grip);
    assert_eq!(h.state().layout.toolbar.orientation, Orientation::Horizontal);
    // Dropped at the left edge, it docks again.
    let grip = h.get_by_label(toolbar::GRIP_LABEL).rect().center();
    drag(&mut h, grip, pos2(20.0, 400.0));
    assert_eq!(h.state().layout.tools_dock, Some(DockSide::Left));
}

#[test]
fn ctrl_click_picks_layers_and_align_moves_them() {
    let mut h = harness();
    h.run();
    // Two blocks on two layers.
    let mut ids = Vec::new();
    for x in [100.0, 600.0] {
        let s = &mut h.state_mut().session;
        let _ = s.execute(onepaint_engine::Command::AddLayer);
        let poly = vec![[x, 100.0], [x + 200.0, 100.0], [x + 200.0, 300.0], [x, 300.0]];
        let _ = s.execute(onepaint_engine::Command::SelectShape {
            contours: vec![poly],
            mode: onepaint_selection::Mode::Replace,
            antialias: false,
        });
        let _ = s.execute(onepaint_engine::Command::FillSelection);
        let _ = s.execute(onepaint_engine::Command::Deselect);
        ids.push(s.active().to_string());
    }
    // Layers is docked and open.
    h.run();
    let names: Vec<String> = ids.iter().map(|id| h.state().session.doc().find(id).unwrap().name().to_string()).collect();
    // The second block's layer is active; Ctrl-clicking the first picks both.
    let at = h.get_by_label(&names[0]).rect().center();
    click_with(&mut h, at, egui::Modifiers::COMMAND);
    assert_eq!(h.state().layer_picks.len(), 2, "{:?}", h.state().layer_picks);
    h.state_mut().popover = None;
    dock::set_panel_open(h.state_mut(), PanelId::Align, true);
    h.run();
    h.get_by_label("Align left edges").click();
    h.run();
    let s = &h.state().session;
    let left = |id: &str| s.doc().layer(id).unwrap().pixels.content_bounds().unwrap().x;
    assert_eq!((left(&ids[0]), left(&ids[1])), (0, 0));
    // A plain click clears the picks.
    let at = h.get_by_label(&names[0]).rect().center();
    click_with(&mut h, at, Default::default());
    assert!(h.state().layer_picks.is_empty());
}

#[test]
fn narrow_windows_keep_the_bars_apart_and_compact_folds_the_docks() {
    let mut h = harness_sized(1000.0, 700.0);
    h.run();
    let top = h.get_by_label("Help").rect();
    let bar = h.state().toolbar.rect.unwrap();
    assert!(bar.top() >= top.bottom(), "tool bar {bar:?} below the header {top:?}");
    assert!(bar.right() <= 1000.0);
    // Below 900 px the tool bar is a strip and docked panels go home.
    let mut h = harness_sized(820.0, 700.0);
    h.state_mut().layout.set_placement(PanelId::Layers, Placement::Dock { side: DockSide::Right }, None);
    h.run();
    let app = h.state();
    let bar = app.toolbar.rect.unwrap();
    assert!(bar.bottom() <= 700.0 - crate::status_bar::HEIGHT + 0.5 && bar.width() > 700.0, "{bar:?}");
    assert_eq!(app.canvas.stage.width(), 820.0, "no dock room on a narrow window");
    h.get_by_label("Layers").click();
    h.run();
    assert_eq!(h.state().popover, Some(Popover::Layers), "the docked panel opens as its popover");
}

#[test]
fn panels_join_into_a_floating_tab_group() {
    let mut h = harness();
    h.run();
    let l = &mut h.state_mut().layout;
    l.set_placement(PanelId::Align, Placement::Float { x: 300.0, y: 120.0 }, None);
    l.set_placement(PanelId::Palettes, Placement::Float { x: 700.0, y: 300.0 }, None);
    l.set_open(PanelId::Align, true);
    l.set_open(PanelId::Palettes, true);
    h.run();
    let from = h.get_by_label("Close Palettes").rect().center() - vec2(120.0, 0.0);
    let onto = h.get_by_label("Close Transform & Align").rect().center() - vec2(100.0, 0.0);
    drag(&mut h, from, onto);
    let app = h.state();
    assert_eq!(app.layout.groups.len(), 1, "{:?}", app.layout.placements);
    let g = app.layout.groups.values().next().unwrap();
    assert_eq!(g.members, vec![PanelId::Align, PanelId::Palettes]);
    assert!(h.query_by_label("Close these panels").is_some());
}

#[test]
fn help_has_a_guide_to_the_panel_tool() {
    let mut h = harness();
    h.run();
    h.state_mut().popover = Some(Popover::Help);
    h.run();
    h.get_by_label("Guide").click();
    h.run();
    assert!(h.query_by_label("Drag inside a panel").is_some());
    assert!(h.query_by_label("Drag the status-bar swatch onto the canvas").is_some());
}

/// Spec 56: Properties edits the active layer's style. A built-in style
/// applies in one click; an effect can be added, opened and switched off.
#[test]
fn properties_edit_the_layer_style() {
    let mut h = harness();
    h.state_mut().layout.set_placement(PanelId::Properties, Placement::Dock { side: DockSide::Right }, None);
    dock::set_panel_open(h.state_mut(), PanelId::Properties, true);
    // Properties gets the dock's height to itself.
    dock::set_panel_open(h.state_mut(), PanelId::Layers, false);
    h.run();
    let id = h.state().session.active().to_string();
    let styles = |h: &Harness<'_, App>| h.state().session.doc().find(&id).and_then(|n| n.as_layer()).and_then(|l| l.styles());
    assert!(styles(&h).is_none());
    h.get_by_label("Ink Outline").click();
    h.run();
    let st = styles(&h).expect("styled");
    assert_eq!(st.effects.len(), 1);
    assert_eq!(st.effects[0].kind, onepaint_doc::styles::EffectKind::Stroke);
    // Add a drop shadow: it goes on top, open for editing.
    h.get_by_label("Drop Shadow").click();
    h.run();
    let st = styles(&h).unwrap();
    assert_eq!(st.effects[0].kind, onepaint_doc::styles::EffectKind::DropShadow);
    assert!(h.get_all_by_label("Distance").count() > 0, "its controls are open");
    // Remove it again, with the × on its row.
    let row = h.get_all_by_label("Drop Shadow").map(|n| n.rect().center().y).fold(f32::MAX, f32::min);
    let x = h.get_all_by_label("×").min_by(|a, b| (a.rect().center().y - row).abs().total_cmp(&(b.rect().center().y - row).abs())).unwrap();
    x.click();
    h.run();
    assert_eq!(styles(&h).unwrap().effects.len(), 1);
    // One undo step per edit.
    h.state_mut().session.execute(onepaint_engine::Command::Undo).unwrap();
    assert_eq!(styles(&h).unwrap().effects.len(), 2);
}

/// Spec 56: the current style saves as the user's own, applies in a click
/// like the built-ins, and deletes with its ×.
#[test]
fn a_style_saves_as_a_preset_and_applies() {
    let mut h = harness();
    h.state_mut().layout.set_placement(PanelId::Properties, Placement::Dock { side: DockSide::Right }, None);
    dock::set_panel_open(h.state_mut(), PanelId::Properties, true);
    // Properties gets the dock's height to itself.
    dock::set_panel_open(h.state_mut(), PanelId::Layers, false);
    h.run();
    let id = h.state().session.active().to_string();
    let styles = |h: &Harness<'_, App>| h.state().session.doc().find(&id).and_then(|n| n.as_layer()).and_then(|l| l.styles());
    h.get_by_label("Neon").click();
    h.run();
    h.state_mut().style_name = "Glow".into();
    h.get_by_label("Save style").click();
    h.run();
    assert_eq!(h.state().style_presets.list.len(), 1);
    assert_eq!(h.state().style_presets.list[0].name, "Glow");
    assert!(h.state().style_name.is_empty());
    h.get_by_label("Ink Outline").click();
    h.run();
    assert_eq!(styles(&h).unwrap().effects.len(), 1);
    h.get_by_label("Glow").click();
    h.run();
    assert_eq!(styles(&h), h.state().style_presets.list.first().map(|p| p.styles.clone()));
    let chip = h.get_by_label("Glow").rect().right_center();
    let x = h.get_all_by_label("×").min_by(|a, b| a.rect().center().distance(chip).total_cmp(&b.rect().center().distance(chip))).unwrap();
    x.click();
    h.run();
    assert!(h.state().style_presets.list.is_empty());
}

/// Spec 56: a gradient overlay's stops edit on a bar: a click adds a stop,
/// which the current colour can then recolour.
#[test]
fn gradient_overlay_stops_edit_on_the_bar() {
    let mut h = harness();
    h.state_mut().layout.set_placement(PanelId::Properties, Placement::Dock { side: DockSide::Right }, None);
    dock::set_panel_open(h.state_mut(), PanelId::Properties, true);
    // Properties gets the dock's height to itself.
    dock::set_panel_open(h.state_mut(), PanelId::Layers, false);
    h.run();
    let id = h.state().session.active().to_string();
    let stops = |h: &Harness<'_, App>| {
        let st = h.state().session.doc().find(&id).and_then(|n| n.as_layer()).and_then(|l| l.styles()).unwrap();
        st.effects.iter().find(|e| e.kind == onepaint_doc::styles::EffectKind::GradientOverlay).unwrap().stops.clone()
    };
    h.get_by_label("Gold").click();
    h.run();
    assert_eq!(stops(&h).len(), 3);
    // The effect's row, above the Add chips.
    h.get_all_by_label("Gradient Overlay").min_by(|a, b| a.rect().top().total_cmp(&b.rect().top())).unwrap().click();
    h.run();
    let bar = h.get_by_label("Gradient: 3 stops").rect();
    click_with(&mut h, egui::pos2(bar.left() + 7.0 + (bar.width() - 14.0) * 0.25, bar.top() + 8.0), Default::default());
    let s = stops(&h);
    assert_eq!(s.len(), 4);
    assert!((s[3]["pos"].as_f64().unwrap() - 0.25).abs() < 0.02, "{s:?}");
    h.state_mut().session.execute(onepaint_engine::Command::SetColor { rgba: onepaint_color::Rgba::new(1.0, 0.0, 0.0, 1.0) }).unwrap();
    h.run();
    // The swatch beside the label.
    let l = h.get_by_label("Stop colour").rect();
    click_with(&mut h, egui::pos2(l.right() + 16.0, l.center().y), Default::default());
    assert_eq!(stops(&h)[3]["color"], serde_json::json!([1.0, 0.0, 0.0]));
    // Drag its handle along; the others stay.
    let bar = h.get_by_label("Gradient: 4 stops").rect();
    let x = |p: f32| bar.left() + 7.0 + (bar.width() - 14.0) * p;
    drag(&mut h, egui::pos2(x(0.25), bar.top() + 26.0), egui::pos2(x(0.6), bar.top() + 26.0));
    let s = stops(&h);
    assert!((s[3]["pos"].as_f64().unwrap() - 0.6).abs() < 0.02, "{s:?}");
    assert_eq!(s[1]["pos"].as_f64(), Some(0.5));
}

/// Every id in `menus`, submenus included.
fn menu_ids(menus: &[onepaint_ui_kit::menu_bar::Menu]) -> std::collections::HashSet<u32> {
    use onepaint_ui_kit::menu_bar::MenuEntry;
    fn walk(e: &[MenuEntry], out: &mut std::collections::HashSet<u32>) {
        for x in e {
            match x {
                MenuEntry::Item(i) => {
                    out.insert(i.id);
                }
                MenuEntry::Sub(_, s) => walk(s, out),
                _ => {}
            }
        }
    }
    let mut out = std::collections::HashSet::new();
    for m in menus {
        walk(&m.entries, &mut out);
    }
    out
}

/// Spec 65: everything the menus can do shows up, in the state it belongs
/// to (happypaint `menu-reachability.test.ts`); the old "…" menu is gone.
#[test]
fn every_menu_command_is_reachable() {
    use crate::menus::{Cmd, Picked, build, decode};
    let mut h = harness();
    h.run();
    let mut seen = menu_ids(&build(h.state()));
    // Print preview, animation, a mask, a smart filter.
    {
        let app = h.state_mut();
        let mut v = app.canvas.view_modes();
        v.proof = true;
        app.canvas.set_view_modes(v);
        crate::timeline::toggle(app);
        let _ = app.session.execute(Command::AddMask);
        let id = app.session.active().to_string();
        let params = onepaint_filters::default_params(onepaint_filters::Kind::Invert);
        let _ = app.session.execute(Command::AddSmartFilter { id, kind: "invert".into(), params });
    }
    seen.extend(menu_ids(&build(h.state())));
    // A group, then a text layer.
    let _ = h.state_mut().session.execute(Command::AddGroup);
    seen.extend(menu_ids(&build(h.state())));
    let spec = onepaint_text::TextSpec { text: "Hi".into(), ..Default::default() };
    let _ = h.state_mut().session.execute(Command::AddText { spec });
    seen.extend(menu_ids(&build(h.state())));
    let missing: Vec<Cmd> =
        Cmd::ALL.iter().copied().filter(|c| !seen.iter().any(|id| matches!(decode(*id), Some(Picked::Cmd(x)) if x == *c))).collect();
    assert!(missing.is_empty(), "not in any menu: {missing:?}");
    // Every filter and adjustment kind is in Adjust.
    let kinds = seen.iter().filter(|id| matches!(decode(**id), Some(Picked::Kind(_)))).count();
    assert_eq!(kinds, onepaint_filters::Kind::ALL.len());
    assert!(h.query_by_label("Menu").is_none(), "no second action list");
}

#[test]
fn menus_run_their_command_and_escape_closes() {
    let mut h = harness();
    h.run();
    let n = h.state().session.doc().root.len();
    crate::tests::menu_pick(&mut h, "Layer", "New layer");
    assert_eq!(h.state().session.doc().root.len(), n + 1);
    assert!(!onepaint_ui_kit::menu_bar::is_open(&h.ctx), "picking closes the menu");
    // Esc closes an open menu; the canvas keeps its tool.
    h.get_by_label("Image").click();
    h.run();
    assert!(onepaint_ui_kit::menu_bar::is_open(&h.ctx));
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(!onepaint_ui_kit::menu_bar::is_open(&h.ctx));
    // A click on the canvas that closes a menu doesn't paint.
    h.get_by_label("Edit").click();
    h.run();
    let before = h.state().session.history_len();
    click_with(&mut h, pos2(640.0, 420.0), Default::default());
    h.run();
    assert!(!onepaint_ui_kit::menu_bar::is_open(&h.ctx));
    assert_eq!(h.state().session.history_len(), before, "no dab");
}

/// Spec 65 phase 2: the options row drives the brush, the tool and the view.
#[test]
fn the_options_row_drives_the_brush_the_tool_and_the_zoom() {
    use egui::accesskit::Role;
    let mut h = harness();
    h.run();
    // The brush strip: pressure overrides and the stabiliser.
    h.get_by_label("Size").click();
    h.run();
    assert!(h.state().settings.force_size_pressure);
    h.get_by_label("Stabilizer").click();
    h.run();
    assert!(h.state().session.current_brush().stabilizer.as_ref().is_some_and(|s| s.enabled));
    // The foreground swatch opens the colour popover under itself.
    let fg = h.get_by_label("Foreground colour").rect();
    h.get_by_label("Foreground colour").click();
    h.run();
    assert_eq!(h.state().popover, Some(Popover::Color));
    let at = h.state().row_anchor.unwrap();
    assert!(at.0 == Popover::Color && (at.1.x - fg.left()).abs() < 1.0 && at.1.y > fg.bottom());
    h.state_mut().popover = None;
    // Fill: Wash shows its own settings.
    h.state_mut().set_tool(Tool::Fill);
    h.run();
    assert!(h.query_by_role_and_label(Role::Slider, "Tolerance").is_some());
    assert!(h.query_by_role_and_label(Role::Slider, "Water").is_none());
    h.get_by_label("Wash").click();
    h.run();
    assert!(h.state().canvas.options.fill_wash);
    assert!(h.query_by_role_and_label(Role::Slider, "Water").is_some());
    // The zoom menu at the end of the row.
    let z = h.get_by_label("Zoom").rect();
    h.get_by_label("Zoom").click();
    h.run();
    crate::tests::click_near(&mut h, "100%", z);
    assert!((h.state().canvas.view.scale - 1.0).abs() < 1e-9);
}

/// Spec 65 phase 4: as the title bar, the header has the window controls,
/// which drive the window; with the system's title bar it doesn't.
#[test]
fn the_header_stands_in_for_the_title_bar() {
    let mut h = harness();
    h.run();
    assert!(h.query_by_label("Maximize").is_none(), "the system's title bar has them");
    h.state_mut().custom_title = true;
    h.run();
    let sent = |h: &mut Harness<'_, App>, label: &str| {
        h.get_by_label(label).click();
        h.step();
        h.output().viewport_output.get(&egui::ViewportId::ROOT).map(|v| v.commands.clone()).unwrap_or_default()
    };
    assert!(sent(&mut h, "Maximize").contains(&egui::ViewportCommand::Maximized(true)));
    assert!(sent(&mut h, "Minimize").contains(&egui::ViewportCommand::Minimized(true)));
    assert!(sent(&mut h, "Close").contains(&egui::ViewportCommand::Close));
}

/// Spec 65 phase 5: below 900 px the menus fold into one and the zoom
/// leaves the options row for the status bar.
#[test]
fn narrow_windows_fold_the_menus_and_the_zoom() {
    let mut h = harness_sized(850.0, 700.0);
    h.run();
    assert!(h.query_by_label("File").is_none() && h.query_by_label("Zoom").is_none());
    assert!(h.query_by_label("Zoom in").is_some(), "the status bar's zoom");
    crate::tests::menu_pick(&mut h, "Menu", "New canvas…");
    assert_eq!(h.state().popover, Some(Popover::NewDoc));
    // Wide again: the eight menus.
    let mut h = harness();
    h.run();
    assert!(h.query_by_label("Menu").is_none() && h.query_by_label("File").is_some());
}

/// Spec 65 phase 6: Help ▸ Manual opens the manual; Next and the contents
/// move between its sections.
#[test]
fn help_opens_the_manual() {
    let mut h = harness();
    h.run();
    crate::tests::menu_pick(&mut h, "Help", "Manual");
    assert_eq!(h.state().popover, Some(Popover::Manual));
    assert_eq!(h.state().manual_section, 0);
    h.get_by_label("Next").click();
    h.run();
    assert_eq!(h.state().manual_section, 1);
    h.get_by_label("Comic panels").click();
    h.run();
    let want = crate::manual::sections().iter().position(|s| s.title == "Comic panels").unwrap();
    assert_eq!(h.state().manual_section, want);
}

pub(crate) fn key(h: &mut Harness<'_, App>, key: egui::Key, modifiers: egui::Modifiers) {
    h.event(Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers });
    h.step();
    h.event(Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers });
    h.step();
}

/// Ctrl/⌘+K opens the command palette over every tool and menu command;
/// typing ranks them, Enter runs the first, Esc closes (happypaint v0.204.11).
/// Both themes.
#[test]
fn the_command_palette_finds_and_runs_commands() {
    for light in [false, true] {
        let mut h = harness();
        h.run();
        if light {
            let ctx = h.ctx.clone();
            h.state_mut().toggle_theme(&ctx);
            h.run();
        }
        let open = |h: &mut Harness<'_, App>, query: &str| {
            key(h, egui::Key::K, egui::Modifiers::COMMAND);
            assert_eq!(h.state().popover, Some(Popover::CommandPalette));
            h.event(Event::Text(query.into()));
            h.step();
            h.step();
        };
        // A tool, by an artist's word for it.
        open(&mut h, "bucket");
        key(&mut h, egui::Key::Enter, egui::Modifiers::NONE);
        h.run();
        assert_eq!(h.state().popover, None);
        assert_eq!(h.state().session.tool(), Tool::Fill);
        // A menu command.
        let layers = h.state().session.doc().root.len();
        open(&mut h, "new layer");
        key(&mut h, egui::Key::Enter, egui::Modifiers::NONE);
        h.run();
        assert_eq!(h.state().session.doc().root.len(), layers + 1);
        // ↓ moves to the next match; Esc closes without running anything.
        open(&mut h, "blur");
        assert!(h.query_by_label("Gaussian Blur").is_some(), "filters are listed");
        key(&mut h, egui::Key::ArrowDown, egui::Modifiers::NONE);
        key(&mut h, egui::Key::Escape, egui::Modifiers::NONE);
        h.run();
        assert_eq!(h.state().popover, None);
        // The menus open it too, and Ctrl+K closes it again.
        crate::tests::menu_pick(&mut h, "Edit", "Command palette…");
        assert_eq!(h.state().popover, Some(Popover::CommandPalette));
        assert!(h.query_by_label("Eraser").is_some(), "an empty query lists everything");
        key(&mut h, egui::Key::K, egui::Modifiers::COMMAND);
        assert_eq!(h.state().popover, None);
    }
}

#[test]
fn the_palette_lists_tools_and_menu_rows_once() {
    let mut h = harness();
    h.run();
    let app = h.state();
    assert!(matches!(crate::palette::find(app, "Eraser"), Some(crate::palette::Target::Action(_))));
    assert!(matches!(crate::palette::find(app, "New layer"), Some(crate::palette::Target::Menu(_))));
    assert_eq!(crate::palette::find(app, "Command palette"), None, "it leaves itself out");
    let (items, _) = crate::palette::items(app);
    let mut titles: Vec<_> = items.iter().map(|i| (i.category.clone(), i.path.clone(), i.title.clone())).collect();
    let n = titles.len();
    titles.sort();
    titles.dedup();
    assert_eq!(titles.len(), n, "no row twice");
    assert!(n > 100, "{n} commands");
}

/// Scrolling the Brushes panel leaves its search and library actions in
/// place, docked and floating (happypaint v0.204.18); the sliders scroll up
/// with the list.
#[test]
fn the_brushes_panel_keeps_its_header_while_scrolling() {
    for placement in [Placement::Dock { side: DockSide::Right }, Placement::Float { x: 500.0, y: 90.0 }] {
        let mut h = harness_sized(1400.0, 640.0);
        h.state_mut().layout.set_placement(PanelId::Brush, placement.clone(), None);
        h.state_mut().layout.set_open(PanelId::Brush, true);
        h.run();
        let pinned = h.get_by_label("Import brushes…").rect();
        let studio = h.get_by_label("Brush studio…").rect();
        // Wheel over the list, well below the header.
        let over = pinned.center() + vec2(0.0, 160.0);
        h.event(Event::PointerMoved(over));
        for _ in 0..20 {
            h.event(Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, -400.0),
                phase: egui::TouchPhase::Move,
                modifiers: egui::Modifiers::NONE,
            });
            h.step();
        }
        h.run();
        let after = h.get_by_label("Import brushes…").rect();
        assert_eq!(after.top(), pinned.top(), "{placement:?}: the actions stay put");
        let now = h.get_by_label("Brush studio…").rect();
        assert!(now.top() < studio.top(), "{placement:?}: the body scrolled, {studio} → {now}, wheel at {over}");
    }
}

/// Document Properties gives the saved file's real size (happypaint v0.208.2,
/// review F25), and says when unsaved work isn't in it.
#[test]
fn document_properties_report_the_stored_size() {
    let mut h = harness();
    h.run();
    h.state_mut().popover = Some(Popover::Paper);
    h.run();
    assert!(h.query_by_label("Not saved to a file yet.").is_some());

    let path = std::env::temp_dir().join(format!("onepaint-stored-size-{}.happypaint", std::process::id()));
    let bytes = onepaint_formats::write_happypaint(h.state().session.doc(), None, "t").unwrap();
    std::fs::write(&path, &bytes).unwrap();
    let len = h.state().session.history_len();
    let app = h.state_mut();
    app.path = Some(path.clone());
    app.saved_history_len = Some(len);
    h.run();
    let size = crate::memory::format_file_size(bytes.len() as u64);
    assert!(h.query_by_label(&format!("The saved file is {size}.")).is_some(), "{size}");

    h.state_mut().saved_history_len = None;
    h.run();
    assert!(h.query_by_label(&format!("The saved file is {size}; unsaved changes aren't in it yet.")).is_some());
    let _ = std::fs::remove_file(&path);
}

/// happypaint v0.209.0: Ellipse has an Anti-alias chip (on by default) that
/// gives the committed selection a soft edge; off, the edge is hard. The
/// Feather field takes any radius up to 1000 px, with or without a selection.
#[test]
fn ellipse_selection_anti_alias_and_the_feather_field() {
    for light in [false, true] {
        let mut h = harness();
        h.run();
        if light {
            let ctx = h.ctx.clone();
            h.state_mut().toggle_theme(&ctx);
        }
        h.state_mut().set_tool(Tool::SelectEllipse);
        h.run();
        assert!(h.query_by_label("Feather").is_some(), "the feather field shows before any selection");
        assert!(h.query_by_label("Anti-alias").is_some());
        assert!(h.state().canvas.options.select_antialias, "on by default");
        let screen = |h: &Harness<'_, App>, d: [f64; 2]| {
            let (rect, v) = (h.state().canvas.screen_rect, h.state().canvas.view);
            let s = v.doc_to_screen(d);
            pos2(rect.left() + s[0] as f32, rect.top() + s[1] as f32)
        };
        let soft =
            |h: &Harness<'_, App>| h.state().session.selection().map_or(0, |m| m.data().iter().filter(|&&v| v != 0 && v != 255).count());
        let (a, b) = (screen(&h, [100.0, 100.0]), screen(&h, [400.0, 300.0]));
        // Marching ants keep repainting once there is a selection: fixed steps.
        let drag = |h: &mut Harness<'_, App>| {
            h.event(Event::PointerMoved(a));
            h.step();
            press(h, a, true, Default::default());
            for i in 1..=12 {
                h.event(Event::PointerMoved(a + (b - a) * (i as f32 / 12.0)));
                h.step();
            }
            press(h, b, false, Default::default());
            h.run_steps(3);
        };
        drag(&mut h);
        assert!(soft(&h) > 50, "anti-aliased edge: {}", soft(&h));

        h.get_by_label("Anti-alias").click();
        h.run_steps(3);
        assert!(!h.state().canvas.options.select_antialias);
        drag(&mut h);
        assert!(h.state().session.selection().is_some());
        assert_eq!(soft(&h), 0, "hard edge");

        h.state_mut().set_tool(Tool::SelectRect);
        h.run_steps(3);
        assert!(h.query_by_label("Anti-alias").is_none(), "the rectangle has no such option");
        h.state_mut().session.execute(Command::SetFeather { radius: 750.0 }).unwrap();
        assert_eq!(h.state().session.feather(), 750.0);
    }
}

/// happypaint v0.209.0: the Transform & Align panel types exact numbers into
/// the Move tool's box. Typing arms the Move tool; Apply commits one step.
#[test]
fn the_transform_fields_edit_the_move_box() {
    for light in [false, true] {
        let mut h = harness();
        h.run();
        if light {
            let ctx = h.ctx.clone();
            h.state_mut().toggle_theme(&ctx);
        }
        let s = &mut h.state_mut().session;
        s.execute(Command::AddLayer).unwrap();
        let poly = onepaint_selection::rect_polygon([100.0, 100.0], [300.0, 200.0]);
        s.execute(Command::SelectShape { contours: vec![poly], mode: onepaint_selection::Mode::Replace, antialias: false }).unwrap();
        s.execute(Command::FillSelection).unwrap();
        s.execute(Command::Deselect).unwrap();
        let id = s.active().to_string();
        let undo = s.history_len();
        let l = &mut h.state_mut().layout;
        l.set_placement(PanelId::Align, Placement::Float { x: 300.0, y: 120.0 }, None);
        l.set_open(PanelId::Align, true);
        h.run();
        // Before any move the fields read the layer's box.
        let spin = egui::accesskit::Role::SpinButton;
        assert!(h.query_by_role_and_label(spin, "W").is_some(), "a W field");
        assert_ne!(h.state().session.tool(), Tool::Move);

        // Typing W (aspect linked) arms the Move tool and scales both sides.
        h.get_by_label("Width and height unlinked: tap to keep the aspect ratio").click();
        h.run();
        assert!(h.state().xform_link_aspect);
        let patch = onepaint_engine::transform_numeric::FieldsPatch { w: Some(400.0), ..Default::default() };
        crate::align_ui::set_fields(h.state_mut(), patch);
        h.run();
        assert_eq!(h.state().session.tool(), Tool::Move);
        let (_, b) = h.state().session.transform_state().unwrap();
        let doc = [f64::from(h.state().session.doc().width), f64::from(h.state().session.doc().height)];
        let f = h.state().canvas.xform.fields(doc, b);
        assert!((f.w - 400.0).abs() < 1e-6 && (f.h - 200.0).abs() < 1e-6, "{f:?}");
        assert!((f.x - 100.0).abs() < 1e-6 && (f.y - 100.0).abs() < 1e-6, "the top-left stays: {f:?}");

        // Apply commits it as one step.
        h.get_all_by_label("Apply").last().unwrap().click();
        h.run();
        let s = &h.state().session;
        assert_eq!(s.history_len(), undo + 1);
        let r = s.doc().layer(&id).unwrap().pixels.content_bounds().unwrap();
        assert_eq!((r.x, r.y, r.w, r.h), (100, 100, 400, 200));

        // Typed into the field itself: X moves the box.
        h.get_by_role_and_label(spin, "X").click();
        h.run();
        h.event(Event::Key { key: egui::Key::A, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND });
        h.event(Event::Text("40".into()));
        h.event(Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() });
        h.run();
        let (_, b) = h.state().session.transform_state().unwrap();
        let f = h.state().canvas.xform.fields(doc, b);
        assert!((f.x - 40.0).abs() < 1e-6, "{f:?}");
        assert!((f.w - 400.0).abs() < 1e-6, "{f:?}");
    }
}

/// happypaint v0.168: layers Ctrl-clicked in the Layers panel move together
/// with the Move tool, under one box, as one undo step.
#[test]
fn the_move_tool_moves_every_picked_layer() {
    let mut h = harness();
    h.run();
    let mut ids = Vec::new();
    for x in [100.0, 400.0] {
        let s = &mut h.state_mut().session;
        s.execute(Command::AddLayer).unwrap();
        let poly = onepaint_selection::rect_polygon([x, 100.0], [x + 100.0, 200.0]);
        s.execute(Command::SelectShape { contours: vec![poly], mode: onepaint_selection::Mode::Replace, antialias: false }).unwrap();
        s.execute(Command::FillSelection).unwrap();
        s.execute(Command::Deselect).unwrap();
        ids.push(s.active().to_string());
    }
    h.run();
    let name = h.state().session.doc().find(&ids[0]).unwrap().name().to_string();
    let at = h.get_by_label(&name).rect().center();
    click_with(&mut h, at, egui::Modifiers::COMMAND);
    assert_eq!(h.state().layer_picks.len(), 2);
    h.state_mut().set_tool(Tool::Move);
    h.run();
    let mut moving = h.state().session.transform_layers();
    moving.sort();
    let mut want = ids.clone();
    want.sort();
    assert_eq!(moving, want, "both picked layers are lifted");
    let (_, b) = h.state().session.transform_state().unwrap();
    assert_eq!((b.x, b.w), (100, 400), "one box around both");

    let undo = h.state().session.history_len();
    let from = h.state().canvas.doc_to_win([150.0, 150.0]);
    let to = h.state().canvas.doc_to_win([150.0, 250.0]);
    drag(&mut h, pos2(from[0] as f32, from[1] as f32), pos2(to[0] as f32, to[1] as f32));
    key(&mut h, egui::Key::Enter, egui::Modifiers::NONE);
    h.run();
    let s = &h.state().session;
    assert_eq!(s.history_len(), undo + 1, "one undo step");
    for (id, x) in ids.iter().zip([150, 450]) {
        let l = s.doc().layer(id).unwrap();
        assert!(l.pixels.get(x, 150)[3] < 0.5 && l.pixels.get(x, 260)[3] > 0.99, "{id} moved down");
    }
}

/// happypaint's multi-select bar: Ctrl/⌘-clicked layers get Group, Merge
/// (scattered picks too, v0.208.3), Hide and a colour label, each one step.
#[test]
fn the_layers_bar_acts_on_the_picked_layers() {
    for light in [false, true] {
        let mut h = harness();
        h.run();
        if light {
            let ctx = h.ctx.clone();
            h.state_mut().toggle_theme(&ctx);
        }
        let mut ids = Vec::new();
        for x in [100.0, 300.0, 500.0] {
            let s = &mut h.state_mut().session;
            s.execute(Command::AddLayer).unwrap();
            let poly = onepaint_selection::rect_polygon([x, 100.0], [x + 100.0, 200.0]);
            s.execute(Command::SelectShape { contours: vec![poly], mode: onepaint_selection::Mode::Replace, antialias: false }).unwrap();
            s.execute(Command::FillSelection).unwrap();
            s.execute(Command::Deselect).unwrap();
            ids.push(s.active().to_string());
        }
        h.run();
        assert!(h.query_by_label("Merge").is_none(), "no bar without picks");
        // The top layer is active; Ctrl-click the bottom one: a scattered pair.
        let name = h.state().session.doc().find(&ids[0]).unwrap().name().to_string();
        let at = h.get_by_label(&name).rect().center();
        click_with(&mut h, at, egui::Modifiers::COMMAND);
        assert_eq!(h.state().layer_picks.len(), 2);
        assert!(h.query_by_label("2 selected").is_some());

        let n = h.state().session.history_len();
        h.get_by_label("Hide").click();
        h.run();
        let shown = |h: &Harness<'_, App>, id: &str| h.state().session.doc().find(id).unwrap().visible();
        assert!(!shown(&h, &ids[0]) && !shown(&h, &ids[2]) && shown(&h, &ids[1]));
        assert_eq!(h.state().session.history_len(), n + 1, "one step");
        h.get_by_label("Show").click();
        h.run();
        assert!(shown(&h, &ids[0]) && shown(&h, &ids[2]));
        // The bar's swatch, not the Properties panel's.
        let y = h.get_by_label("2 selected").rect().center().y;
        let at = h.get_all_by_label("green").map(|n| n.rect().center()).min_by(|a, b| (a.y - y).abs().total_cmp(&(b.y - y).abs())).unwrap();
        click_with(&mut h, at, Default::default());
        assert_eq!(h.state().session.color_label(&ids[2]).as_deref(), Some("green"));
        assert_eq!(h.state().session.color_label(&ids[0]).as_deref(), Some("green"));

        if light {
            h.get_by_label("Group").click();
            h.run();
            let g = h.state().session.active().to_string();
            assert_eq!(h.state().session.doc().parent_of(&ids[0]).flatten(), Some(g.clone()));
            assert_eq!(h.state().session.doc().parent_of(&ids[2]).flatten(), Some(g));
            assert_eq!(h.state().session.doc().parent_of(&ids[1]).flatten(), None, "the layer between stays out");
        } else {
            h.get_by_label("Merge").click();
            h.run();
            let s = &h.state().session;
            assert!(s.doc().find(&ids[2]).is_none(), "the top pick merged down");
            let l = s.doc().layer(&ids[0]).unwrap();
            assert!(l.pixels.get(150, 150)[3] > 0.99 && l.pixels.get(550, 150)[3] > 0.99);
            assert_eq!(l.pixels.get(350, 150)[3], 0.0, "the layer between stays its own");
            assert!(s.doc().layer(&ids[1]).is_some());
        }
        assert!(h.state().layer_picks.is_empty(), "the picks clear");
    }
}

#[test]
fn licence_dialog_checks_the_form_before_any_request() {
    let mut h = harness();
    // Help ▸ Licence… is in the menu (and so in the command palette).
    let help = crate::menus::build(h.state()).into_iter().find(|m| m.title == "Help").map(|m| format!("{:?}", m.entries));
    assert!(help.is_some_and(|e| e.contains("Licence…") && e.contains("Check for updates…")));
    h.state_mut().popover = Some(Popover::Licence);
    h.run();
    h.get_by_label("Activate").click();
    h.run();
    assert!(h.query_by_label_contains("Enter the email address you used to buy onepaint").is_some());
    assert!(h.state().licence.status() == onepaint_licence::LicenceStatus::None);
}

fn click_steps(h: &mut Harness<'_, App>, p: Pos2) {
    h.event(Event::PointerMoved(p));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Default::default() });
        h.step();
    }
    h.run_steps(4);
}

/// Undo History (happypaint v0.217.0): named rows; clicking one goes there,
/// and Ctrl+Z walks the same list. Drawn in both themes.
#[test]
fn undo_history_lists_named_steps_and_goes_back() {
    for light in [false, true] {
        let mut h = harness();
        h.run();
        let kind = if light { onepaint_ui_kit::ThemeKind::Light } else { onepaint_ui_kit::ThemeKind::Dark };
        onepaint_ui_kit::install(&h.ctx, kind);
        let app = h.state_mut();
        app.session.execute(Command::AddLayer).unwrap();
        app.session.execute(Command::SelectAll).unwrap();
        app.session.execute(Command::FillSelection).unwrap();
        app.session.execute(Command::Deselect).unwrap();
        app.layout.set_placement(PanelId::History, Placement::Float { x: 300.0, y: 120.0 }, None);
        app.layout.set_open(PanelId::History, true);
        h.run();
        let done = h.state().session.history_labels().0.len();
        assert!(h.query_by_label("Fill").is_some(), "the newest step is named");
        assert!(h.query_by_label("Start").is_some());
        // Back at Fill the selection is back too, and its ants keep the UI
        // repainting: step a fixed number of frames.
        let at = h.get_by_label("Fill").rect().center();
        click_steps(&mut h, at);
        let (now, redo) = h.state().session.history_labels();
        assert_eq!(redo, ["Deselect"], "the step after Fill can be redone");
        assert_eq!(now.len(), done - 1);
        let at = h.get_by_label("Start").rect().center();
        click_steps(&mut h, at);
        assert_eq!(h.state().session.history_labels().0.len(), 0);
        assert!(h.query_by_label(&format!("0 steps · {done} to redo")).is_some());
    }
}

/// Navigator (happypaint v0.217.0): a drag on the picture centres the
/// canvas view there; the buttons run the View menu's actions.
#[test]
fn the_navigator_centres_the_view_where_dragged() {
    let mut h = harness();
    h.run();
    let app = h.state_mut();
    app.layout.set_placement(PanelId::Navigator, Placement::Float { x: 300.0, y: 120.0 }, None);
    app.layout.set_open(PanelId::Navigator, true);
    app.canvas.view.set_scale_at([0.0, 0.0], 2.0);
    h.run();
    let pic = h.get_by_label("Canvas view: press or drag to move it").rect();
    drag(&mut h, pic.center(), pic.left_top() + vec2(2.0, 2.0));
    let v = &h.state().canvas.view;
    let mid = v.screen_to_doc([v.view_size[0] / 2.0, v.view_size[1] / 2.0]);
    let doc = h.state().session.doc();
    assert!(mid[0] < doc.width as f64 * 0.1 && mid[1] < doc.height as f64 * 0.1, "view centred near the top-left: {mid:?}");
    let at = h.get_by_label("Fit to screen").rect().center();
    click_with(&mut h, at, Default::default());
    assert_eq!(h.state().canvas.view.offset, [0.0, 0.0]);
    let at = h.get_by_label("Mirror left–right (view only)").rect().center();
    click_with(&mut h, at, Default::default());
    assert!(h.state().canvas.view.flip[0]);
}

fn type_into(h: &mut Harness<'_, App>, role: egui::accesskit::Role, label: &str, text: &str) {
    h.get_by_role_and_label(role, label).click();
    h.run();
    h.event(Event::Key { key: egui::Key::A, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND });
    h.event(Event::Text(text.into()));
    h.event(Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() });
    h.run();
}

/// The Pro workspace (happypaint v0.216.0): Krita's panels dock right, the
/// side sliders give way to Size and Opacity fields that take arithmetic,
/// the Move tool's options row gets the transform fields with a reference
/// point, and Paint comes back as it was left.
#[test]
fn the_pro_workspace_docks_krita_panels_and_types_numbers() {
    use crate::workspace::Workspace;
    let mut h = harness_sized(1400.0, 900.0);
    h.run();
    let spin = egui::accesskit::Role::SpinButton;
    assert!(h.query_by_role_and_label(spin, "Size").is_none(), "Paint has the side sliders instead");
    let app = h.state_mut();
    app.workspaces.set(Workspace::Pro, &mut app.layout, 1400.0).unwrap();
    h.run();
    for p in [PanelId::Navigator, PanelId::Color, PanelId::Brush, PanelId::Layers, PanelId::History] {
        assert_eq!(h.state().layout.placement(p), Placement::Dock { side: crate::layout::DockSide::Right }, "{p:?}");
    }
    assert!(h.query_by_label("Close Undo History").is_some() || h.query_by_label("Undo History").is_some());
    // Size takes arithmetic: `*2` doubles it, once.
    h.state_mut().set_tool(Tool::Brush);
    h.run();
    let before = h.state().session.current_brush().size;
    type_into(&mut h, spin, "Size", "*2");
    let after = h.state().session.current_brush().size;
    assert!((after - (before * 2.0).min(h.state().settings.max_brush_size)).abs() < 0.06, "{before} → {after}");
    type_into(&mut h, spin, "Opacity", "50");
    assert!((h.state().session.current_brush().opacity - 0.5).abs() < 1e-6);

    // The Move tool's fields, measured from the centre.
    let s = &mut h.state_mut().session;
    s.execute(Command::AddLayer).unwrap();
    let poly = onepaint_selection::rect_polygon([100.0, 100.0], [300.0, 200.0]);
    s.execute(Command::SelectShape { contours: vec![poly], mode: onepaint_selection::Mode::Replace, antialias: false }).unwrap();
    s.execute(Command::FillSelection).unwrap();
    s.execute(Command::Deselect).unwrap();
    h.state_mut().set_tool(Tool::Move);
    h.run();
    h.get_by_label("Reference point: Centre").click();
    h.run();
    assert_eq!(h.state().settings.transform_ref, onepaint_engine::transform_numeric::RefPoint::CENTRE);
    type_into(&mut h, spin, "X", "500");
    let (_, b) = h.state().session.transform_state().unwrap();
    let doc = [f64::from(h.state().session.doc().width), f64::from(h.state().session.doc().height)];
    let f = h.state().canvas.xform.fields_at(doc, b, onepaint_engine::transform_numeric::RefPoint::CENTRE);
    assert!((f.x - 500.0).abs() < 1e-6, "the centre went to x = 500: {f:?}");
    type_into(&mut h, spin, "W", "50%");
    let f = h.state().canvas.xform.fields_at(doc, b, onepaint_engine::transform_numeric::RefPoint::CENTRE);
    assert!((f.w - 100.0).abs() < 1e-6 && (f.x - 500.0).abs() < 1e-6, "half as wide about the centre: {f:?}");

    // Back to Paint: its layout as it was.
    let app = h.state_mut();
    app.workspaces.set(Workspace::Paint, &mut app.layout, 1400.0).unwrap();
    h.run();
    assert_eq!(h.state().layout.order, crate::layout::Layout::default().order);
}

/// Help ▸ Copy diagnostic report (happypaint v0.241.13): the menu row runs
/// it, and the text copied carries the health log and the machine.
#[test]
fn copy_diagnostic_report_runs_from_help() {
    let mut h = harness();
    h.run();
    h.state_mut().health.log(crate::diagnostics::kind::SAVE_FAILED, Some("disk full"));
    h.get_by_label("Help").click();
    h.run();
    h.get_by_label("Copy diagnostic report").click();
    h.step();
    let copied = h
        .output()
        .platform_output
        .commands
        .iter()
        .any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t.contains("save-failed — disk full")));
    let toast = h.state().toast.as_ref().map(|t| t.0.clone()).unwrap_or_default();
    assert!(toast.starts_with("Diagnostic report copied"), "{toast:?}");
    assert!(copied, "the report went to the clipboard");
    let text = crate::diagnostics::app_report(h.state(), &h.ctx);
    assert!(text.contains("diagnostic report") && text.contains("Window: 1200×800"), "{text}");
    assert!(text.contains("save-failed — disk full"), "{text}");
}

/// Spec 66 V2: on a vector layer the Shape tool adds an editable shape in
/// the vector style; Select Shape picks, moves, scales, duplicates, copies,
/// pastes, edits points and deletes, each one undo step.
#[test]
fn groups_isolate_and_shapes_compound_and_clip() {
    use onepaint_engine::vector::edit;
    use onepaint_stroke::bezier::{PathAnchor, PathFill, PathSpec, Subpath};
    // A real frame rate, so two clicks count as a double-click.
    let mut h = Harness::builder()
        .with_size(vec2(1200.0, 800.0))
        .with_step_dt(1.0 / 60.0)
        .with_max_steps(400)
        .build_eframe(|cc| App::new(cc, None));
    h.run();
    let at = |h: &Harness<'_, App>, d: [f64; 2]| {
        let (rect, v) = (h.state().canvas.screen_rect, h.state().canvas.view);
        let s = v.doc_to_screen(d);
        pos2(rect.left() + s[0] as f32, rect.top() + s[1] as f32)
    };
    let click_doc = |h: &mut Harness<'_, App>, d: [f64; 2]| {
        let p = at(h, d);
        click_with(h, p, egui::Modifiers::NONE);
    };
    let double_doc = |h: &mut Harness<'_, App>, d: [f64; 2]| {
        let p = at(h, d);
        double_click(h, p);
    };
    let sq = |x: f64, y: f64, s: f64| PathSpec {
        subpaths: vec![Subpath {
            anchors: [[x, y], [x + s, y], [x + s, y + s], [x, y + s]].iter().map(|p| PathAnchor::corner(p[0], p[1])).collect(),
            closed: true,
        }],
        fill: Some(PathFill { color: [0.2, 0.4, 0.8], opacity: 1.0, ..Default::default() }),
        ..Default::default()
    };
    h.state_mut().session.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let id = h.state().session.active().to_string();
    let specs = vec![sq(100.0, 100.0, 100.0), sq(150.0, 150.0, 100.0), sq(400.0, 100.0, 100.0)];
    h.state_mut().session.execute(Command::SetPathObjects { id: id.clone(), specs, tree: None, live: false }).unwrap();
    key(&mut h, egui::Key::V, egui::Modifiers::NONE);
    let paths = |h: &Harness<'_, App>| h.state().session.paths(&id);
    let sel = |h: &Harness<'_, App>| h.state().canvas.vector.sel.clone();

    // Group A and B; a click on either picks the whole group.
    h.state_mut().canvas.vector.select(&id, vec![0, 1]);
    key(&mut h, egui::Key::G, egui::Modifiers::COMMAND);
    assert!(edit::list_groups(h.state().session.vector_tree(&id).as_deref()).len() == 1, "grouped");
    click_doc(&mut h, [450.0, 150.0]);
    assert_eq!(sel(&h), [2]);
    click_doc(&mut h, [125.0, 170.0]);
    assert_eq!(sel(&h), [0, 1], "the group as a unit");

    // A double-click goes inside the group: shapes pick one by one.
    double_doc(&mut h, [125.0, 170.0]);
    assert!(h.state().canvas.vector.isolation.is_some(), "isolated");
    assert_eq!(sel(&h), [0]);
    click_doc(&mut h, [230.0, 200.0]);
    assert_eq!(sel(&h), [1]);
    // A shape outside the group leaves it.
    click_doc(&mut h, [450.0, 150.0]);
    assert!(h.state().canvas.vector.isolation.is_none());
    assert_eq!(sel(&h), [2]);
    // In again, then Esc leaves and drops the selection.
    double_doc(&mut h, [125.0, 170.0]);
    assert!(h.state().canvas.vector.isolation.is_some());
    key(&mut h, egui::Key::Escape, egui::Modifiers::NONE);
    assert!(h.state().canvas.vector.isolation.is_none() && sel(&h).is_empty());

    // Ctrl+7: B (on top) clips A.
    h.state_mut().canvas.vector.select(&id, vec![0, 1]);
    key(&mut h, egui::Key::G, egui::Modifiers::COMMAND | egui::Modifiers::SHIFT);
    h.state_mut().canvas.vector.select(&id, vec![0, 1]);
    key(&mut h, egui::Key::Num7, egui::Modifiers::COMMAND);
    let groups = edit::list_groups(h.state().session.vector_tree(&id).as_deref());
    assert!(groups.len() == 1 && groups[0].group.clip, "a clip group: {groups:?}");
    key(&mut h, egui::Key::Num7, egui::Modifiers::COMMAND | egui::Modifiers::ALT);
    assert!(edit::list_groups(h.state().session.vector_tree(&id).as_deref()).is_empty(), "released");

    // Ctrl+8: one compound shape; releasing splits it again.
    h.state_mut().canvas.vector.select(&id, vec![0, 2]);
    key(&mut h, egui::Key::Num8, egui::Modifiers::COMMAND);
    assert_eq!(paths(&h).len(), 2);
    let c = sel(&h)[0];
    assert_eq!(paths(&h)[c].subpaths.len(), 2);
    key(&mut h, egui::Key::Num8, egui::Modifiers::COMMAND | egui::Modifiers::ALT | egui::Modifiers::SHIFT);
    assert_eq!(paths(&h).len(), 3);
}

#[test]
fn shape_rows_in_layers_select_hide_rename_and_restack() {
    use onepaint_engine::vector::edit;
    use onepaint_stroke::bezier::{PathAnchor, PathFill, PathSpec, Subpath};
    let mut h = Harness::builder()
        .with_size(vec2(1200.0, 800.0))
        .with_step_dt(1.0 / 60.0)
        .with_max_steps(400)
        .build_eframe(|cc| App::new(cc, None));
    h.run();
    let sq = |x: f64, c: [f32; 3]| PathSpec {
        subpaths: vec![Subpath {
            anchors: [[x, 100.0], [x + 50.0, 100.0], [x + 50.0, 150.0], [x, 150.0]]
                .iter()
                .map(|p| PathAnchor::corner(p[0], p[1]))
                .collect(),
            closed: true,
        }],
        fill: Some(PathFill { color: c, opacity: 1.0, ..Default::default() }),
        ..Default::default()
    };
    h.state_mut().session.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let id = h.state().session.active().to_string();
    let specs = vec![sq(100.0, [1.0, 0.0, 0.0]), sq(200.0, [0.0, 1.0, 0.0]), sq(300.0, [0.0, 0.0, 1.0])];
    h.state_mut().session.execute(Command::SetPathObjects { id: id.clone(), specs, tree: None, live: false }).unwrap();
    h.run();
    let paths = |h: &Harness<'_, App>| h.state().session.paths(&id);
    // Shape rows (the style bar's Path ▾ menu is a "Path" too, up top).
    let rows = |h: &Harness<'_, App>| -> Vec<Pos2> {
        h.get_all_by_label("Path").map(|n| n.rect()).filter(|r| r.top() > 120.0).map(|r| r.center()).collect()
    };

    h.get_by_label("Show the shapes (3)").click();
    h.run();
    assert_eq!(rows(&h).len(), 3, "three shape rows");
    // Rows run top first: the first is the last shape.
    let first = rows(&h)[0];
    click_with(&mut h, first, egui::Modifiers::NONE);
    assert_eq!(h.state().session.tool(), Tool::SelectShape);
    assert_eq!(h.state().canvas.vector.sel, [2]);
    let second = rows(&h)[1];
    click_with(&mut h, second, egui::Modifiers::SHIFT);
    assert_eq!(h.state().canvas.vector.sel, [1, 2]);

    // The eye hides one shape (one undo step).
    let n = h.state().session.history_len();
    h.get_all_by_label("Hide the shape").next().unwrap().click();
    h.run();
    assert!(paths(&h)[2].hidden);
    assert_eq!(h.state().session.history_len(), n + 1);
    h.get_by_label("Show the shape").click();
    h.run();
    assert!(!paths(&h)[2].hidden);

    // Group the two; the group row renames on a double-click.
    key(&mut h, egui::Key::G, egui::Modifiers::COMMAND);
    let group = h.get_by_label("Group 1").rect().center();
    // Let the earlier clicks age, so egui doesn't count a triple click.
    for _ in 0..45 {
        h.step();
    }
    double_click(&mut h, group);
    h.event(egui::Event::Key { key: egui::Key::A, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND });
    h.event(egui::Event::Text("Leaves".into()));
    h.step();
    key(&mut h, egui::Key::Enter, egui::Modifiers::NONE);
    let groups = edit::list_groups(h.state().session.vector_tree(&id).as_deref());
    assert_eq!(groups[0].group.name, "Leaves");

    // Drag the bottom row (the red shape) above the group: it comes to the
    // front.
    let bottom = *rows(&h).last().unwrap();
    let top = h.get_by_label("Leaves").rect();
    drag(&mut h, bottom, pos2(top.center().x, top.top() - 3.0));
    let t = edit::tree_of(h.state().session.vector_tree(&id).as_deref(), &paths(&h));
    let red = paths(&h).iter().position(|s| s.fill.as_ref().is_some_and(|f| f.color == [1.0, 0.0, 0.0])).unwrap();
    let red_id = paths(&h)[red].id.clone().unwrap();
    assert!(
        matches!(t.last(), Some(onepaint_engine::vector::tree::VectorNode::Shape { id }) if *id == red_id),
        "the red shape on top: {t:?}"
    );
}

#[test]
fn smart_guides_snap_a_moved_shape_to_its_neighbour() {
    use onepaint_stroke::bezier::{PathAnchor, PathFill, PathSpec, Subpath};
    let mut h = harness();
    h.run();
    let sq = |x: f64, y: f64| PathSpec {
        subpaths: vec![Subpath {
            anchors: [[x, y], [x + 100.0, y], [x + 100.0, y + 100.0], [x, y + 100.0]]
                .iter()
                .map(|p| PathAnchor::corner(p[0], p[1]))
                .collect(),
            closed: true,
        }],
        fill: Some(PathFill { color: [0.2, 0.4, 0.8], opacity: 1.0, ..Default::default() }),
        ..Default::default()
    };
    h.state_mut().session.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let id = h.state().session.active().to_string();
    // A at 300–400 (x), B further right at 600–700, both at y 300–400.
    let specs = vec![sq(300.0, 300.0), sq(600.0, 700.0)];
    h.state_mut().session.execute(Command::SetPathObjects { id: id.clone(), specs, tree: None, live: false }).unwrap();
    key(&mut h, egui::Key::V, egui::Modifiers::NONE);
    let at = |h: &Harness<'_, App>, d: [f64; 2]| {
        let (rect, v) = (h.state().canvas.screen_rect, h.state().canvas.view);
        let s = v.doc_to_screen(d);
        pos2(rect.left() + s[0] as f32, rect.top() + s[1] as f32)
    };
    let left = |h: &Harness<'_, App>| h.state().session.paths(&id)[1].subpaths[0].anchors[0].x;
    // Drag B left so its left edge lands 3 doc px from A's right edge (400):
    // it snaps onto it.
    let scale = h.state().canvas.view.scale;
    let drag_by = |h: &mut Harness<'_, App>, dx: f64, m: egui::Modifiers| {
        let from = at(h, [650.0, 750.0]);
        let to = at(h, [650.0 + dx, 750.0]);
        h.event(Event::PointerMoved(from));
        h.step();
        press(h, from, true, m);
        for i in 1..=10 {
            h.event_modifiers(Event::PointerMoved(from + (to - from) * (i as f32 / 10.0)), m);
            h.step();
        }
        press(h, to, false, m);
        h.run();
    };
    let want = 400.0 + 3.0;
    drag_by(&mut h, want - 600.0, egui::Modifiers::NONE);
    assert!((left(&h) - 400.0).abs() < 1e-6, "snapped to A's right edge: {} (scale {scale})", left(&h));
    // Ctrl held: no snapping for that drag.
    h.state_mut().session.execute(Command::Undo).unwrap();
    h.run();
    drag_by(&mut h, want - 600.0, egui::Modifiers::COMMAND);
    assert!((left(&h) - 400.0).abs() > 1.0, "Ctrl turns guides off: {}", left(&h));
    // Ctrl+U turns them off for good.
    h.state_mut().session.execute(Command::Undo).unwrap();
    key(&mut h, egui::Key::U, egui::Modifiers::COMMAND);
    assert!(!h.state().settings.smart_guides);
    drag_by(&mut h, want - 600.0, egui::Modifiers::NONE);
    assert!((left(&h) - 400.0).abs() > 1.0, "smart guides off: {}", left(&h));
    h.state_mut().settings.smart_guides = true;
}

#[test]
fn symbols_make_copy_edit_place_and_break() {
    use onepaint_stroke::bezier::{PathAnchor, PathFill, PathSpec, Subpath};
    let mut h = Harness::builder()
        .with_size(vec2(1200.0, 800.0))
        .with_step_dt(1.0 / 60.0)
        .with_max_steps(400)
        .build_eframe(|cc| App::new(cc, None));
    h.run();
    h.state_mut().settings.smart_guides = false;
    let sq = |x: f64, y: f64| PathSpec {
        subpaths: vec![Subpath {
            anchors: [[x, y], [x + 100.0, y], [x + 100.0, y + 100.0], [x, y + 100.0]]
                .iter()
                .map(|p| PathAnchor::corner(p[0], p[1]))
                .collect(),
            closed: true,
        }],
        fill: Some(PathFill { color: [0.2, 0.4, 0.8], opacity: 1.0, ..Default::default() }),
        ..Default::default()
    };
    h.state_mut().session.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let id = h.state().session.active().to_string();
    h.state_mut()
        .session
        .execute(Command::SetPathObjects { id: id.clone(), specs: vec![sq(100.0, 100.0), sq(250.0, 100.0)], tree: None, live: false })
        .unwrap();
    key(&mut h, egui::Key::V, egui::Modifiers::NONE);
    let paths = |h: &Harness<'_, App>| h.state().session.paths(&id);
    let at = |h: &Harness<'_, App>, d: [f64; 2]| {
        let (rect, v) = (h.state().canvas.screen_rect, h.state().canvas.view);
        let s = v.doc_to_screen(d);
        pos2(rect.left() + s[0] as f32, rect.top() + s[1] as f32)
    };
    let inst = |p: &PathSpec| p.symbol.as_ref().map(|l| l.instance.clone());

    // New Symbol: both squares, one copy; the library keeps it.
    h.state_mut().canvas.vector.select(&id, vec![0, 1]);
    crate::symbols_ui::new_symbol(h.state_mut(), 0.0);
    h.run();
    let p = paths(&h);
    assert!(p[0].symbol.is_some() && inst(&p[0]) == inst(&p[1]), "one copy: {:?}", p[0].symbol);
    assert_eq!(h.state().session.symbol_library().len(), 1);
    let n = h.state().session.history_len();

    // Duplicate: a second copy, a new instance; a click picks it whole.
    key(&mut h, egui::Key::J, egui::Modifiers::COMMAND);
    let p = paths(&h);
    assert_eq!(p.len(), 4);
    assert!(inst(&p[2]) == inst(&p[3]) && inst(&p[2]) != inst(&p[0]));
    // Copy 2 sits 10 px along: click its first square.
    h.state_mut().canvas.vector.sel.clear();
    let first = at(&h, [130.0, 180.0]);
    click_with(&mut h, first, egui::Modifiers::NONE);
    assert_eq!(h.state().canvas.vector.sel.len(), 2, "a copy picks whole");

    // Double-click copy 2's second square (on top, at 260–360): edit that
    // copy; drag the square 40 px down; Esc: copy 1's square follows.
    for _ in 0..45 {
        h.step();
    }
    // Inside the square, clear of the selection's corner and edge handles
    // (their hit area in doc px grows as the view zooms out).
    let target = at(&h, [300.0, 150.0]);
    double_click(&mut h, target);
    let iso = h.state().canvas.vector.isolation.clone();
    assert!(iso.as_ref().is_some_and(|i| i.symbol.is_some()), "editing a copy: {iso:?}");
    assert_eq!(h.state().canvas.vector.sel, [3], "one part inside the copy");
    let to = at(&h, [300.0, 190.0]);
    drag(&mut h, target, to);
    key(&mut h, egui::Key::Escape, egui::Modifiers::NONE);
    h.run();
    let y = |s: &PathSpec| s.subpaths[0].anchors[0].y;
    let p = paths(&h);
    assert_eq!((y(&p[3]), y(&p[0])), (150.0, 100.0), "the edit, and copy 1's other square stays");
    assert!((y(&p[1]) - 140.0).abs() < 1e-6, "copy 1 followed: {}", y(&p[1]));

    // Place from the Symbols panel: a third copy, selected.
    crate::menus::open_panel(h.state_mut(), crate::layout::PanelId::Symbols);
    h.run();
    h.get_by_label("Place").click();
    h.run();
    let p = paths(&h);
    assert_eq!(p.len(), 6);
    assert_eq!(h.state().canvas.vector.sel, [4, 5]);
    assert_eq!(onepaint_engine::vector::symbols::symbols_in(std::slice::from_ref(&p))[0].2, 3);

    // Break Link: plain shapes again.
    crate::symbols_ui::break_link(h.state_mut(), 0.0);
    h.run();
    assert!(paths(&h)[4].symbol.is_none());
    assert!(h.state().session.history_len() > n);
}

#[test]
fn type_on_path_follows_a_shape_and_outlines_make_shapes() {
    use onepaint_stroke::bezier::{PathAnchor, PathSpec, PathStroke, StrokeKind, Subpath};
    let mut h = harness();
    h.run();
    let toast = |h: &Harness<'_, App>| h.state().toast.as_ref().map(|t| t.0.clone()).unwrap_or_default();
    h.state_mut().session.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let vid = h.state().session.active().to_string();
    let line = PathSpec {
        subpaths: vec![Subpath { anchors: vec![PathAnchor::corner(100.0, 300.0), PathAnchor::corner(900.0, 300.0)], closed: false }],
        stroke: Some(PathStroke { kind: Some(StrokeKind::Plain), size: 2.0, opacity: 1.0, ..Default::default() }),
        ..Default::default()
    };
    h.state_mut().session.execute(Command::SetPathObjects { id: vid.clone(), specs: vec![line], tree: None, live: false }).unwrap();
    h.state_mut().set_tool(Tool::SelectShape);
    {
        let app = h.state_mut();
        app.canvas.vector.sync(&app.session);
    }
    // Nothing picked: says so.
    crate::text_shapes::type_on_path(h.state_mut(), 0.0);
    assert_eq!(toast(&h), "Select one shape to put type on");
    h.state_mut().canvas.vector.sel = vec![0];
    crate::text_shapes::type_on_path(h.state_mut(), 0.0);
    let s = &h.state().session;
    let tl = s.active().to_string();
    let spec = &s.texts(&tl)[0];
    assert_eq!(spec.text, "Type on a path");
    assert_eq!((spec.x, spec.y), (100.0, 300.0));
    assert_eq!(spec.on_path.as_ref().unwrap().source.as_ref().unwrap().layer, vid);
    assert_eq!(s.tool(), Tool::Text);
    assert!(h.state().canvas.text_edit.as_ref().is_some_and(|te| te.target == Some((tl.clone(), 0))));
    h.run();
    // The editor shows the path rows.
    assert!(h.query_by_label("Flip").is_some() && h.query_by_label("Release").is_some());
    // Drag the end bracket to the middle of the line: the text ends there.
    let spec = h.state().canvas.text_edit.as_ref().unwrap().spec.clone();
    let (_, end) = onepaint_text::outline::path_handles(&spec).unwrap();
    let at = |d: [f64; 2]| {
        let w = h.state().canvas.doc_to_win(d);
        pos2(w[0] as f32, w[1] as f32)
    };
    let (from, to) = (at(end), at([500.0, 300.0]));
    drag(&mut h, from, to);
    let tl_end = h.state().session.texts(&tl)[0].on_path.as_ref().unwrap().end;
    assert!(tl_end.is_some_and(|e| (e - 0.5).abs() < 0.02), "{tl_end:?}");
    // Create Outlines on the edited object.
    crate::text_shapes::create_outlines_here(h.state_mut(), 0.0);
    assert!(toast(&h).starts_with("Created outlines: "), "{}", toast(&h));
    let s = &h.state().session;
    assert!(!s.is_text_layer(s.active()) && s.paths(s.active()).len() >= 10);
    // Nothing to outline on a vector layer.
    crate::text_shapes::create_outlines_here(h.state_mut(), 0.0);
    assert_eq!(toast(&h), "Select a text layer or text object to create outlines");
}

#[test]
fn without_a_licence_the_vector_tools_and_layer_count_are_gated() {
    let mut h = harness();
    h.state_mut().as_unlicensed = true;
    h.run();
    // A locked tool keeps the current one and says why.
    let was = h.state().session.tool();
    h.state_mut().set_tool(Tool::SelectShape);
    assert_eq!(h.state().session.tool(), was);
    assert_eq!(h.state().locked.as_ref().map(|l| l.0.as_str()), Some("Select Shape needs a onepaint licence."));
    // The two marked menu items.
    let menus = format!("{:?}", crate::menus::build(h.state()).iter().map(|m| &m.entries).collect::<Vec<_>>());
    assert!(menus.contains("New vector layer (licence)") && menus.contains("Import SVG as vector layer… (licence)"));
    // Enter licence opens Help ▸ Licence… (step: a run outlasts the prompt).
    h.step();
    h.step();
    h.get_by_label("Enter licence").click();
    h.run();
    assert!(h.state().locked.is_none());
    assert_eq!(h.state().popover, Some(crate::Popover::Licence));
    h.state_mut().popover = None;
    // Ten layers, then no more.
    for _ in 0..12 {
        let _ = h.state_mut().session.execute(Command::AddLayer);
    }
    h.step();
    assert_eq!(onepaint_engine::layer_limit::layer_count(&h.state().session.doc().root), 10);
    assert_eq!(h.state().locked.as_ref().map(|l| l.0.as_str()), Some("Without a licence a drawing can have 10 layers."));
    // Free tools stay free.
    h.state_mut().set_tool(Tool::Pen);
    assert_eq!(h.state().session.tool(), Tool::Pen);
}

#[test]
fn svg_imports_as_a_vector_layer() {
    let mut h = harness();
    h.run();
    let toast = |h: &Harness<'_, App>| h.state().toast.as_ref().map(|t| t.0.clone()).unwrap_or_default();
    let layers = h.state().session.doc().root.len();
    // Bigger than the canvas: scaled to fit, from the top-left.
    let (w, ht) = (h.state().session.doc().width, h.state().session.doc().height);
    let (bw, bh) = (f64::from(w) * 2.0, f64::from(ht) * 2.0);
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{bw}" height="{bh}"><rect width="{bw}" height="10" fill="red"/><circle cx="50" cy="50" r="20"/><text>x</text></svg>"#
    );
    crate::vector_io::import_text(h.state_mut(), &svg, "logo", 0.0);
    assert_eq!(toast(&h), "Imported 2 shapes, scaled to 50% to fit (1 text / image item skipped)");
    h.run();
    let s = &h.state().session;
    assert_eq!(s.doc().root.len(), layers + 1);
    assert_eq!(s.doc().layer(s.active()).unwrap().name, "logo");
    let specs = s.paths(s.active());
    assert_eq!(specs.len(), 2);
    let b = onepaint_engine::vector::select::geometry_box(&specs[..1]).unwrap();
    assert!((b[2] - f64::from(w)).abs() < 1e-6, "{b:?}");
    crate::vector_io::import_text(h.state_mut(), "<svg xmlns='http://www.w3.org/2000/svg'><text>hi</text></svg>", "t", 0.0);
    assert_eq!(toast(&h), "No shapes to import — that SVG holds only text or images");
    crate::vector_io::import_text(h.state_mut(), "hello", "t", 0.0);
    assert_eq!(toast(&h), "That file is not an SVG drawing");
    assert_eq!(h.state().session.doc().root.len(), layers + 1);
}

#[test]
fn artboards_draw_move_duplicate_resize_and_delete() {
    use onepaint_stroke::bezier::{PathAnchor, PathFill, PathSpec, Subpath};
    let mut h = harness();
    h.run();
    h.state_mut().settings.smart_guides = false;
    // A shape to carry: a square at 120–160.
    h.state_mut().session.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let vid = h.state().session.active().to_string();
    let sq = PathSpec {
        subpaths: vec![Subpath {
            anchors: [[120.0, 120.0], [160.0, 120.0], [160.0, 160.0], [120.0, 160.0]]
                .iter()
                .map(|p| PathAnchor::corner(p[0], p[1]))
                .collect(),
            closed: true,
        }],
        fill: Some(PathFill { color: [0.2, 0.4, 0.8], opacity: 1.0, ..Default::default() }),
        ..Default::default()
    };
    h.state_mut().session.execute(Command::SetPathObjects { id: vid.clone(), specs: vec![sq], tree: None, live: false }).unwrap();
    key(&mut h, egui::Key::C, egui::Modifiers::SHIFT);
    assert_eq!(h.state().session.tool(), Tool::Artboard);
    let at = |h: &Harness<'_, App>, d: [f64; 2]| {
        let (rect, v) = (h.state().canvas.screen_rect, h.state().canvas.view);
        let s = v.doc_to_screen(d);
        pos2(rect.left() + s[0] as f32, rect.top() + s[1] as f32)
    };
    let boards = |h: &Harness<'_, App>| h.state().session.artboards();
    let drag_doc = |h: &mut Harness<'_, App>, a: [f64; 2], b: [f64; 2], m: egui::Modifiers| {
        let (pa, pb) = (at(h, a), at(h, b));
        h.event(Event::PointerMoved(pa));
        h.step();
        press(h, pa, true, m);
        for i in 1..=10 {
            h.event_modifiers(Event::PointerMoved(pa + (pb - pa) * (i as f32 / 10.0)), m);
            h.step();
        }
        press(h, pb, false, m);
        h.run();
    };

    // Draw one: 100,100 → 300,250.
    drag_doc(&mut h, [100.0, 100.0], [300.0, 250.0], egui::Modifiers::NONE);
    let b = boards(&h);
    assert_eq!(b.len(), 1);
    assert_eq!((b[0].name.as_str(), b[0].rect()), ("Artboard 1", [100.0, 100.0, 200.0, 150.0]));
    assert_eq!(h.state().canvas.boards.selected.as_deref(), Some(b[0].id.as_str()));

    // Move it 50 right: the square on it comes along, in one undo step.
    let n = h.state().session.history_len();
    drag_doc(&mut h, [200.0, 200.0], [250.0, 200.0], egui::Modifiers::NONE);
    assert_eq!(boards(&h)[0].rect(), [150.0, 100.0, 200.0, 150.0]);
    assert_eq!(h.state().session.paths(&vid)[0].subpaths[0].anchors[0].x, 170.0);
    assert_eq!(h.state().session.history_len(), n + 1);

    // Alt+drag: a copy, picked.
    drag_doc(&mut h, [200.0, 200.0], [200.0, 500.0], egui::Modifiers::ALT);
    let b = boards(&h);
    assert_eq!(b.len(), 2);
    assert_eq!((b[1].name.as_str(), b[1].rect()), ("Artboard 1 copy", [150.0, 400.0, 200.0, 150.0]));
    assert_eq!(h.state().canvas.boards.selected.as_deref(), Some(b[1].id.as_str()));

    // Its south-east handle resizes it.
    drag_doc(&mut h, [350.0, 550.0], [400.0, 600.0], egui::Modifiers::NONE);
    assert_eq!(boards(&h)[1].rect(), [150.0, 400.0, 250.0, 200.0]);
    h.state_mut().session.execute(Command::Undo).unwrap();
    assert_eq!(boards(&h)[1].rect(), [150.0, 400.0, 200.0, 150.0]);

    // The bar's Delete removes the picked one.
    h.run();
    // (The options row's: other panels have a Delete too.)
    let del = h.get_all_by_label("Delete").map(|n| n.rect()).find(|r| r.top() < 100.0).map(|r| r.center()).unwrap();
    click_with(&mut h, del, egui::Modifiers::NONE);
    assert_eq!(boards(&h).len(), 1);
    // A click on the empty canvas picks nothing.
    let empty = at(&h, [700.0, 50.0]);
    click_with(&mut h, empty, egui::Modifiers::NONE);
    assert!(h.state().canvas.boards.selected.is_none());
    assert_eq!(boards(&h).len(), 1);
}

#[test]
fn shape_operations_build_combine_aim_and_offset() {
    use onepaint_engine::vector::style::{StrokeStyle, VectorStyle};
    use onepaint_engine::vector::{gradient, pathfinder::PathfinderOp, select};
    let mut h = harness();
    h.run();
    let at = |h: &Harness<'_, App>, d: [f64; 2]| {
        let (rect, v) = (h.state().canvas.screen_rect, h.state().canvas.view);
        let s = v.doc_to_screen(d);
        pos2(rect.left() + s[0] as f32, rect.top() + s[1] as f32)
    };
    let drag_doc = |h: &mut Harness<'_, App>, a: [f64; 2], b: [f64; 2]| {
        let (a, b) = (at(h, a), at(h, b));
        drag(h, a, b);
    };
    h.state_mut().session.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let id = h.state().session.active().to_string();
    h.state_mut().settings.vector_style = VectorStyle { stroke: StrokeStyle::Plain, width: 4.0, ..Default::default() };
    {
        let o = &mut h.state_mut().canvas.options;
        o.shape_kind = onepaint_stroke::shape::ShapeKind::Rect;
        o.shape_fill = true;
    }
    key(&mut h, egui::Key::U, egui::Modifiers::NONE);
    drag_doc(&mut h, [100.0, 100.0], [300.0, 300.0]);
    drag_doc(&mut h, [200.0, 100.0], [400.0, 300.0]);
    let paths = |h: &Harness<'_, App>| h.state().session.paths(&id);
    let steps = |h: &Harness<'_, App>| h.state().session.history_len();
    assert_eq!(paths(&h).len(), 2);
    let bx = |h: &Harness<'_, App>, i: usize| select::geometry_box([&paths(h)[i]]).unwrap();

    // Select both with a marquee, then Shape Builder: drag from A's own
    // piece across the overlap merges them; B keeps the rest.
    key(&mut h, egui::Key::V, egui::Modifiers::NONE);
    drag_doc(&mut h, [50.0, 50.0], [450.0, 350.0]);
    assert_eq!(h.state().canvas.vector.sel, [0, 1]);
    key(&mut h, egui::Key::M, egui::Modifiers::SHIFT);
    assert!(h.state().canvas.vector.building);
    h.run();
    let n = steps(&h);
    drag_doc(&mut h, [150.0, 200.0], [250.0, 200.0]);
    assert_eq!(steps(&h), n + 1, "one undo step");
    assert_eq!(paths(&h).len(), 2);
    let boxes: Vec<_> = (0..2).map(|i| bx(&h, i)).collect();
    assert!(boxes.iter().any(|b| (b[0] - 100.0).abs() < 1.0 && (b[2] - 200.0).abs() < 1.0), "merged: {boxes:?}");
    assert!(boxes.iter().any(|b| (b[0] - 300.0).abs() < 1.0 && (b[2] - 100.0).abs() < 1.0), "B's rest: {boxes:?}");
    key(&mut h, egui::Key::Escape, egui::Modifiers::NONE);
    assert!(!h.state().canvas.vector.building);
    h.state_mut().session.execute(Command::Undo).unwrap();
    h.run();
    assert_eq!(bx(&h, 1)[0], 200.0, "undo brings both back");

    // Unite: one shape over both, selected.
    h.state_mut().canvas.vector.select(&id, vec![0, 1]);
    crate::vops::run_pathfinder(h.state_mut(), PathfinderOp::Union, 0.0);
    h.run();
    assert_eq!(paths(&h).len(), 1);
    assert_eq!(h.state().canvas.vector.sel, [0]);
    let u = bx(&h, 0);
    assert!((u[0] - 100.0).abs() < 1e-6 && (u[2] - 300.0).abs() < 1e-6, "{u:?}");

    // Fill: Linear, then aim it with a drag on the canvas.
    crate::vops::set_fill_kind(h.state_mut(), gradient::FillKind::Linear);
    crate::vops::toggle_aim(h.state_mut(), 0.0);
    h.run();
    assert!(h.state().canvas.vector.aiming);
    let n = steps(&h);
    drag_doc(&mut h, [150.0, 150.0], [150.0, 250.0]);
    assert_eq!(steps(&h), n + 1);
    let g = paths(&h)[0].fill.as_ref().and_then(|f| f.gradient.clone()).unwrap();
    let (a, b) = gradient::gradient_handles(&g);
    assert!((a[0] - 150.0).abs() < 1.0 && (b[1] - 250.0).abs() < 1.0 && (b[0] - 150.0).abs() < 1.0, "{a:?} {b:?}");
    key(&mut h, egui::Key::Escape, egui::Modifiers::NONE);
    assert!(!h.state().canvas.vector.aiming);

    // Colours… opens the stop editor on the shape: a click on the bar adds
    // a stop to the shape's gradient, one undo step.
    h.get_by_label("Colours…").click();
    h.run();
    let n = steps(&h);
    let bar = h.get_by_label("Gradient: 2 stops").rect();
    click_with(&mut h, pos2(bar.left() + 7.0 + (bar.width() - 14.0) * 0.5, bar.top() + 20.0), egui::Modifiers::NONE);
    h.run();
    let g = paths(&h)[0].fill.as_ref().and_then(|f| f.gradient.clone()).unwrap();
    assert_eq!(g.stops.len(), 3, "a stop added to the shape");
    assert_eq!(steps(&h), n + 1);
    h.state_mut().popover = None;
    h.run();

    // Offset Path 10: a new shape behind, selected, the original kept.
    crate::vops::offset_path(h.state_mut(), 10.0, 0.0);
    h.run();
    assert_eq!(paths(&h).len(), 2);
    assert_eq!(h.state().canvas.vector.sel, [0]);
    let o = bx(&h, 0);
    assert!((o[0] - 90.0).abs() < 0.5 && (o[2] - 320.0).abs() < 0.5, "{o:?}");

    // Outline Stroke on the original: its fill and its stroke as shapes.
    h.state_mut().canvas.vector.select(&id, vec![1]);
    crate::vops::outline_stroke(h.state_mut(), 0.0);
    h.run();
    assert_eq!(paths(&h).len(), 3);
    assert_eq!(h.state().canvas.vector.sel, [1, 2]);
    assert!(paths(&h)[2].stroke.is_none() && paths(&h)[2].subpaths.len() == 2, "the stroke as a ring");
}

#[test]
fn select_shape_edits_the_shapes_of_a_vector_layer() {
    use onepaint_engine::vector::style::{StrokeStyle, VectorStyle};
    let mut h = harness();
    h.run();
    // Exact distances below: no smart guides (they have their own test).
    h.state_mut().settings.smart_guides = false;
    let at = |h: &Harness<'_, App>, d: [f64; 2]| {
        let (rect, v) = (h.state().canvas.screen_rect, h.state().canvas.view);
        let s = v.doc_to_screen(d);
        pos2(rect.left() + s[0] as f32, rect.top() + s[1] as f32)
    };
    let drag_doc = |h: &mut Harness<'_, App>, a: [f64; 2], b: [f64; 2]| {
        let (a, b) = (at(h, a), at(h, b));
        drag(h, a, b);
    };
    let click_doc = |h: &mut Harness<'_, App>, d: [f64; 2], m: egui::Modifiers| {
        let p = at(h, d);
        click_with(h, p, m);
    };
    h.state_mut().session.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let id = h.state().session.active().to_string();
    h.state_mut().settings.vector_style = VectorStyle { stroke: StrokeStyle::Plain, width: 6.0, ..Default::default() };
    {
        let o = &mut h.state_mut().canvas.options;
        o.shape_kind = onepaint_stroke::shape::ShapeKind::Rect;
        o.shape_fill = true;
    }
    key(&mut h, egui::Key::U, egui::Modifiers::NONE);
    let steps = |h: &Harness<'_, App>| h.state().session.history_len();
    let n0 = steps(&h);
    drag_doc(&mut h, [100.0, 100.0], [300.0, 200.0]);
    let paths = |h: &Harness<'_, App>| h.state().session.paths(&id);
    assert_eq!(paths(&h).len(), 1, "one shape");
    assert_eq!(steps(&h), n0 + 1, "one undo step");
    let s = &paths(&h)[0];
    assert!(s.stroke.as_ref().is_some_and(|st| st.is_plain() && st.size == 6.0), "the vector style: {:?}", s.stroke);
    assert!(s.fill.is_some());
    let bx = |h: &Harness<'_, App>, i: usize| onepaint_engine::vector::select::geometry_box([&paths(h)[i]]).unwrap();
    let b0 = bx(&h, 0);
    assert!((b0[0] - 100.0).abs() < 2.0 && (b0[2] - 200.0).abs() < 2.0, "{b0:?}");

    // Select Shape: a click inside picks it; a drag moves it, one step.
    key(&mut h, egui::Key::V, egui::Modifiers::NONE);
    assert_eq!(h.state().session.tool(), Tool::SelectShape);
    click_doc(&mut h, [200.0, 150.0], egui::Modifiers::NONE);
    assert_eq!(h.state().canvas.vector.sel, [0]);
    let n1 = steps(&h);
    drag_doc(&mut h, [200.0, 150.0], [250.0, 170.0]);
    assert_eq!(steps(&h), n1 + 1);
    let b1 = bx(&h, 0);
    assert!((b1[0] - b0[0] - 50.0).abs() < 2.0 && (b1[1] - b0[1] - 20.0).abs() < 2.0, "moved: {b1:?}");
    h.state_mut().session.execute(Command::Undo).unwrap();
    h.run();
    assert!((bx(&h, 0)[0] - b0[0]).abs() < 1e-6, "one undo puts it back");
    assert_eq!(h.state().canvas.vector.sel, [0], "undo keeps the selection");

    // The south-east handle scales from the north-west corner.
    drag_doc(&mut h, [300.0, 200.0], [400.0, 250.0]);
    let b2 = bx(&h, 0);
    assert!((b2[0] - 100.0).abs() < 2.0 && (b2[2] - 300.0).abs() < 3.0 && (b2[3] - 150.0).abs() < 3.0, "scaled: {b2:?}");

    // Duplicate: a copy 10 px along, selected.
    key(&mut h, egui::Key::J, egui::Modifiers::COMMAND);
    assert_eq!(paths(&h).len(), 2);
    assert_eq!(h.state().canvas.vector.sel, [1]);
    assert!((bx(&h, 1)[0] - bx(&h, 0)[0] - 10.0).abs() < 1e-6);
    // Copy and paste: another 10 px along.
    key(&mut h, egui::Key::C, egui::Modifiers::COMMAND);
    key(&mut h, egui::Key::V, egui::Modifiers::COMMAND);
    h.run();
    assert_eq!(paths(&h).len(), 3);
    assert_eq!(h.state().canvas.vector.sel, [2]);
    assert!((bx(&h, 2)[0] - bx(&h, 1)[0] - 10.0).abs() < 1e-6);

    // Edit points: Enter, then drag the first (top-left) corner.
    key(&mut h, egui::Key::Enter, egui::Modifiers::NONE);
    assert!(h.state().canvas.vector.nodes);
    let a0 = paths(&h)[2].subpaths[0].anchors[0];
    drag_doc(&mut h, [a0.x, a0.y], [a0.x - 30.0, a0.y - 40.0]);
    let a1 = paths(&h)[2].subpaths[0].anchors[0];
    assert!((a1.x - a0.x + 30.0).abs() < 1.0 && (a1.y - a0.y + 40.0).abs() < 1.0, "the anchor moved: {a1:?}");
    let (q, r) = (paths(&h)[2].subpaths[0].anchors[1], paths(&h)[1].subpaths[0].anchors[1]);
    assert!((q.x - r.x - 10.0).abs() < 1e-6 && (q.y - r.y - 10.0).abs() < 1e-6, "the rest stays");
    key(&mut h, egui::Key::Escape, egui::Modifiers::NONE);
    assert!(!h.state().canvas.vector.nodes);

    // A marquee from empty canvas takes all three; Delete removes them and
    // the layer stays a vector layer.
    drag_doc(&mut h, [50.0, 50.0], [600.0, 600.0]);
    assert_eq!(h.state().canvas.vector.sel, [0, 1, 2]);
    key(&mut h, egui::Key::Delete, egui::Modifiers::NONE);
    assert!(paths(&h).is_empty());
    assert!(h.state().session.is_path_layer(&id));

    // The brush refuses a vector layer (a notice) instead of rasterising it.
    key(&mut h, egui::Key::B, egui::Modifiers::NONE);
    let n2 = steps(&h);
    drag_doc(&mut h, [100.0, 400.0], [400.0, 420.0]);
    assert!(h.state().session.is_path_layer(&id), "still a vector layer");
    assert_eq!(steps(&h), n2, "nothing painted");
}

#[test]
fn artboards_export_at_two_or_three_times() {
    use onepaint_doc::artboards::Artboard;
    let mut h = harness();
    h.run();
    let b = Artboard { id: "a1".into(), name: "Cover".into(), x: 10.0, y: 10.0, width: 100.0, height: 50.0 };
    h.state_mut().session.execute(Command::SetArtboards { artboards: vec![b] }).unwrap();
    h.state_mut().set_tool(Tool::Artboard);
    h.run();
    assert_eq!(h.state().canvas.boards.scale(), 1);
    // The scale picker beside Export.
    h.get_by_label("1×").click();
    h.run();
    h.get_by_label("2×").click();
    h.run();
    assert_eq!(h.state().canvas.boards.scale(), 2);
    assert!(h.query_by_label("2×").is_some(), "it shows the chosen scale");
    assert_eq!(crate::artboard_tool::scale_suffix(2), "@2x");
    assert_eq!(crate::artboard_tool::scale_suffix(1), "");
}

/// A press the platform sends twice (a pen's contact and its emulated mouse
/// press, a few ms apart) is one stroke and one undo step (happypaint
/// v0.241.35: the Gradient's first stroke was a full-canvas fill).
#[test]
fn a_doubled_press_is_one_stroke_and_one_undo_step() {
    for tool in [Tool::Brush, Tool::Eraser, Tool::Gradient] {
        let mut h = harness();
        h.run();
        h.state_mut().set_tool(tool);
        h.run();
        let before = h.state().session.history_len();
        let (a, b) = (pos2(500.0, 400.0), pos2(640.0, 430.0));
        h.event(Event::PointerMoved(a));
        h.step();
        press(&mut h, a, true, Default::default());
        h.event(Event::PointerMoved(a + egui::vec2(3.0, 1.0)));
        h.step();
        // The second press of the same contact.
        press(&mut h, a + egui::vec2(3.0, 1.0), true, Default::default());
        for i in 1..=8 {
            h.event(Event::PointerMoved(a + (b - a) * (i as f32 / 8.0)));
            h.step();
        }
        press(&mut h, b, false, Default::default());
        h.run();
        assert_eq!(h.state().session.history_len() - before, 1, "{tool:?}");
    }
}

/// happypaint v0.242.0: Simplify, Round Corners and Join, each one undo
/// step on the picked shapes; Ctrl+Alt+J joins.
#[test]
fn simplify_round_corners_and_join() {
    use onepaint_stroke::bezier::{PathAnchor, PathSpec, PathStroke, Subpath};
    let mut h = harness();
    h.run();
    let circle = PathSpec {
        subpaths: vec![Subpath {
            anchors: (0..200)
                .map(|i| {
                    let t = i as f64 * std::f64::consts::TAU / 200.0;
                    PathAnchor::corner(300.0 + 80.0 * t.cos(), 300.0 + 80.0 * t.sin())
                })
                .collect(),
            closed: true,
        }],
        stroke: Some(PathStroke { size: 2.0, opacity: 1.0, ..Default::default() }),
        ..Default::default()
    };
    let open = |pts: &[[f64; 2]]| PathSpec {
        subpaths: vec![Subpath { anchors: pts.iter().map(|p| PathAnchor::corner(p[0], p[1])).collect(), closed: false }],
        stroke: Some(PathStroke { size: 2.0, opacity: 1.0, ..Default::default() }),
        ..Default::default()
    };
    let specs = vec![circle, open(&[[50.0, 50.0], [150.0, 50.0], [150.0, 150.0]]), open(&[[200.0, 150.0], [250.0, 50.0]])];
    h.state_mut().session.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let id = h.state().session.active().to_string();
    h.state_mut().session.execute(Command::SetPathObjects { id: id.clone(), specs, tree: None, live: false }).unwrap();
    key(&mut h, egui::Key::V, egui::Modifiers::NONE);
    let paths = |h: &Harness<'_, App>| h.state().session.paths(&id);
    let count = |s: &PathSpec| s.subpaths.iter().map(|s| s.anchors.len()).sum::<usize>();

    // Simplify the circle: far fewer points, one step; again changes nothing.
    h.state_mut().canvas.vector.select(&id, vec![0]);
    let n = h.state().session.history_len();
    crate::vops::simplify(h.state_mut(), 1.0, 0.0);
    h.run();
    assert!(count(&paths(&h)[0]) <= 12, "{}", count(&paths(&h)[0]));
    assert_eq!(h.state().session.history_len(), n + 1);
    crate::vops::simplify(h.state_mut(), 1.0, 0.0);
    assert_eq!(h.state().session.history_len(), n + 1, "already simple: no step");

    // Round Corners on the open bend: its one inner corner becomes an arc.
    h.state_mut().canvas.vector.select(&id, vec![1]);
    crate::vops::round_corners(h.state_mut(), 10.0, 0.0);
    h.run();
    assert_eq!(count(&paths(&h)[1]), 4, "the corner splits into two arc ends");

    // Ctrl+Alt+J joins the two open paths into one, selected.
    h.state_mut().canvas.vector.select(&id, vec![1, 2]);
    key(&mut h, egui::Key::J, egui::Modifiers::COMMAND | egui::Modifiers::ALT);
    let p = paths(&h);
    assert_eq!(p.len(), 2);
    assert_eq!(h.state().canvas.vector.sel.len(), 1);
    let joined = &p[h.state().canvas.vector.sel[0]];
    assert_eq!(count(joined), 6);
    assert!(!joined.subpaths[0].closed);

    // Join on that one path closes it.
    crate::vops::join(h.state_mut(), 0.0);
    h.run();
    let p = paths(&h);
    assert!(p[h.state().canvas.vector.sel[0]].subpaths[0].closed);
}

/// happypaint v0.242.0: the Shape tool's Star; a drag makes 2n points.
#[test]
fn the_shape_tool_draws_a_star() {
    let mut h = harness();
    h.run();
    h.state_mut().session.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let id = h.state().session.active().to_string();
    key(&mut h, egui::Key::U, egui::Modifiers::NONE);
    {
        let o = &mut h.state_mut().canvas.options;
        (o.shape_kind, o.shape_sides, o.shape_inner) = (onepaint_stroke::shape::ShapeKind::Star, 5, 0.4);
    }
    let r = h.state().canvas.screen_rect;
    drag(&mut h, r.center(), r.center() + egui::vec2(80.0, 0.0));
    let p = h.state().session.paths(&id);
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].subpaths[0].anchors.len(), 10);
}

/// happypaint v0.243.0: Cut mode. C turns it on; a click on an outline
/// opens the path there, a drag across a closed shape cuts it in two.
#[test]
fn cut_mode_scissors_and_knife() {
    use onepaint_stroke::bezier::{PathAnchor, PathFill, PathSpec, Subpath};
    let mut h = harness();
    h.run();
    h.state_mut().settings.smart_guides = false;
    let sq = |x: f64| PathSpec {
        subpaths: vec![Subpath {
            anchors: [[x, 100.0], [x + 100.0, 100.0], [x + 100.0, 200.0], [x, 200.0]]
                .iter()
                .map(|p| PathAnchor::corner(p[0], p[1]))
                .collect(),
            closed: true,
        }],
        fill: Some(PathFill { color: [0.2, 0.4, 0.8], opacity: 1.0, ..Default::default() }),
        ..Default::default()
    };
    h.state_mut().session.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let id = h.state().session.active().to_string();
    h.state_mut()
        .session
        .execute(Command::SetPathObjects { id: id.clone(), specs: vec![sq(100.0), sq(300.0)], tree: None, live: false })
        .unwrap();
    let at = |h: &Harness<'_, App>, d: [f64; 2]| {
        let (rect, v) = (h.state().canvas.screen_rect, h.state().canvas.view);
        let s = v.doc_to_screen(d);
        pos2(rect.left() + s[0] as f32, rect.top() + s[1] as f32)
    };
    let paths = |h: &Harness<'_, App>| h.state().session.paths(&id);

    // C from the brush: Select Shape, Cut mode on.
    key(&mut h, egui::Key::C, egui::Modifiers::NONE);
    assert_eq!(h.state().session.tool(), Tool::SelectShape);
    assert!(h.state().canvas.vector.cutting);

    // Scissors: a click on the first square's top edge opens it.
    let n = h.state().session.history_len();
    let p = at(&h, [150.0, 100.0]);
    click_with(&mut h, p, egui::Modifiers::NONE);
    let ps = paths(&h);
    assert_eq!(ps.len(), 2);
    assert!(!ps[0].subpaths[0].closed, "opened");
    assert_eq!(h.state().session.history_len(), n + 1);

    // Knife: a drag down across the second square cuts it in two.
    let (a, b) = (at(&h, [350.0, 60.0]), at(&h, [350.0, 240.0]));
    drag(&mut h, a, b);
    assert_eq!(paths(&h).len(), 3, "the square is two pieces");
    assert!(h.state().canvas.vector.cutting, "Cut mode stays on");

    // Esc ends Cut mode.
    key(&mut h, egui::Key::Escape, egui::Modifiers::NONE);
    assert!(!h.state().canvas.vector.cutting);
}

/// happypaint v0.243.0: point selection while editing points: Shift+click
/// picks several, they move together, Average lines them up, Delete
/// removes them.
#[test]
fn picked_points_move_average_and_delete() {
    use onepaint_stroke::bezier::{PathAnchor, PathFill, PathSpec, Subpath};
    let mut h = harness();
    h.run();
    h.state_mut().settings.smart_guides = false;
    let spec = PathSpec {
        subpaths: vec![Subpath {
            anchors: [[100.0, 100.0], [200.0, 100.0], [200.0, 200.0], [100.0, 200.0], [60.0, 150.0]]
                .iter()
                .map(|p| PathAnchor::corner(p[0], p[1]))
                .collect(),
            closed: true,
        }],
        fill: Some(PathFill { color: [0.2, 0.4, 0.8], opacity: 1.0, ..Default::default() }),
        ..Default::default()
    };
    h.state_mut().session.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let id = h.state().session.active().to_string();
    h.state_mut().session.execute(Command::SetPathObjects { id: id.clone(), specs: vec![spec], tree: None, live: false }).unwrap();
    key(&mut h, egui::Key::V, egui::Modifiers::NONE);
    h.state_mut().canvas.vector.select(&id, vec![0]);
    h.state_mut().canvas.vector.nodes = true;
    h.run();
    let at = |h: &Harness<'_, App>, d: [f64; 2]| {
        let (rect, v) = (h.state().canvas.screen_rect, h.state().canvas.view);
        let s = v.doc_to_screen(d);
        pos2(rect.left() + s[0] as f32, rect.top() + s[1] as f32)
    };
    let pts = |h: &Harness<'_, App>| h.state().session.paths(&id)[0].subpaths[0].anchors.iter().map(|a| [a.x, a.y]).collect::<Vec<_>>();
    use onepaint_engine::vector::points::AnchorRef;
    let r = |anchor| AnchorRef { sub: 0, anchor };

    // A click picks one point; Shift+click adds another.
    let p = at(&h, [200.0, 100.0]);
    click_with(&mut h, p, egui::Modifiers::NONE);
    let p = at(&h, [200.0, 200.0]);
    click_with(&mut h, p, egui::Modifiers::SHIFT);
    assert_eq!(h.state().canvas.vector.anchors, vec![r(1), r(2)]);

    // Dragging one picked point moves both.
    let (a, b) = (at(&h, [200.0, 100.0]), at(&h, [220.0, 100.0]));
    drag(&mut h, a, b);
    let p = pts(&h);
    assert!((p[1][0] - 220.0).abs() < 0.5 && (p[2][0] - 220.0).abs() < 0.5, "{p:?}");

    // Average (vertical) on a box of the left two points lines up their x.
    let (a, b) = (at(&h, [40.0, 130.0]), at(&h, [110.0, 210.0]));
    drag(&mut h, a, b);
    assert_eq!(h.state().canvas.vector.anchors, vec![r(3), r(4)]);
    crate::vcut::average(h.state_mut(), onepaint_engine::vector::points::AverageAxis::Vertical, 0.0);
    h.run();
    let p = pts(&h);
    assert_eq!(p[3][0], 80.0);
    assert_eq!(p[4][0], 80.0);

    // Delete removes the picked points, the shape stays.
    key(&mut h, egui::Key::Delete, egui::Modifiers::NONE);
    assert_eq!(pts(&h).len(), 3);
    assert_eq!(h.state().session.paths(&id).len(), 1);
}

/// happypaint v0.244.0: Shift+N picks the Pencil; a freehand drag on a
/// vector layer becomes a few smooth anchors, one undo step; a tap adds
/// nothing; on a paint layer it says why it draws nothing.
#[test]
fn the_pencil_fits_a_freehand_stroke() {
    let mut h = harness();
    h.run();
    key(&mut h, egui::Key::N, egui::Modifiers::SHIFT);
    assert_eq!(h.state().session.tool(), Tool::Shape);
    assert_eq!(h.state().canvas.options.shape_kind, onepaint_stroke::shape::ShapeKind::Pencil);
    // A paint layer: a notice, no shape.
    // Single steps: a run would wait the toast out.
    let c = h.state().canvas.screen_rect.center();
    h.event(Event::PointerMoved(c));
    h.step();
    press(&mut h, c, true, Default::default());
    press(&mut h, c, false, Default::default());
    h.step();
    let toast = h.state().toast.as_ref().map(|t| t.0.clone());
    assert!(toast.as_deref().is_some_and(|n| n.contains("vector layer")), "{toast:?}");

    h.state_mut().session.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let id = h.state().session.active().to_string();
    let n = h.state().session.history_len();
    // A wavy stroke, point by point.
    h.event(Event::PointerMoved(c));
    h.step();
    press(&mut h, c, true, Default::default());
    for i in 1..=60 {
        let x = i as f32 * 4.0;
        h.event(Event::PointerMoved(c + vec2(x, 30.0 * (x / 40.0).sin())));
        h.step();
    }
    press(&mut h, c + vec2(240.0, 30.0 * 6f32.sin()), false, Default::default());
    h.run();
    let p = h.state().session.paths(&id);
    assert_eq!(p.len(), 1);
    let a = &p[0].subpaths[0].anchors;
    assert!(!p[0].subpaths[0].closed);
    assert!(a.len() >= 2 && a.len() < 12, "{} anchors", a.len());
    assert_eq!(h.state().session.history_len(), n + 1, "one undo step");
    assert_eq!(h.state().canvas.vector.sel, [0]);
}

/// happypaint v0.252.15: the Blob Brush paints filled shapes, and a second
/// stroke over the first in the same colour merges into it, one undo step
/// each; a mouse stroke takes no pressure profile.
#[test]
fn the_blob_brush_paints_filled_shapes_that_merge() {
    use onepaint_stroke::shape::ShapeKind;
    let mut h = harness();
    h.run();
    key(&mut h, egui::Key::N, egui::Modifiers::SHIFT);
    h.state_mut().canvas.options.shape_kind = ShapeKind::Blob;
    h.run();
    assert!(h.get_all_by_label("Pressure").next().is_some(), "the Pressure toggle shows");
    h.state_mut().session.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let id = h.state().session.active().to_string();
    let c = h.state().canvas.screen_rect.center();
    let stroke = |h: &mut Harness<'_, App>, a: Pos2, b: Pos2| {
        h.event(Event::PointerMoved(a));
        h.step();
        press(h, a, true, Default::default());
        for i in 1..=30 {
            h.event(Event::PointerMoved(a + (b - a) * (i as f32 / 30.0)));
            h.step();
        }
        press(h, b, false, Default::default());
        h.run();
    };
    let n = h.state().session.history_len();
    stroke(&mut h, c - vec2(150.0, 0.0), c + vec2(150.0, 0.0));
    let p = h.state().session.paths(&id);
    assert_eq!(p.len(), 1);
    assert!(p[0].stroke.is_none() && p[0].fill.is_some(), "a filled shape, no stroke");
    assert!(p[0].subpaths[0].closed);
    assert_eq!(h.state().session.history_len(), n + 1, "one undo step");
    let w0 = onepaint_engine::vector::pathfinder::area(&onepaint_engine::vector::pathfinder::spec_area(&p[0]));
    // Across it: merged into the one shape.
    stroke(&mut h, c - vec2(0.0, 120.0), c + vec2(0.0, 120.0));
    let p = h.state().session.paths(&id);
    assert_eq!(p.len(), 1, "the second blob merged into the first");
    let w1 = onepaint_engine::vector::pathfinder::area(&onepaint_engine::vector::pathfinder::spec_area(&p[0]));
    assert!(w1 > w0 * 1.3, "{w0} → {w1}");
    assert_eq!(h.state().session.history_len(), n + 2);
    // The Pencil with a mouse: even, no width profile or pressure.
    h.state_mut().canvas.options.shape_kind = ShapeKind::Pencil;
    stroke(&mut h, c + vec2(-150.0, 200.0), c + vec2(150.0, 220.0));
    let p = h.state().session.paths(&id);
    assert_eq!(p.len(), 2);
    let st = p[1].stroke.as_ref().unwrap();
    assert!(st.pressure.is_none() && st.widths.is_none());
}

#[test]
fn global_swatches_link_recolour_and_delete() {
    use onepaint_engine::LayerProps;
    use onepaint_stroke::bezier::{PathAnchor, PathFill, PathSpec, PathStroke, StrokeKind, Subpath};
    let mut h = harness();
    h.run();
    let sq = |x: f64| PathSpec {
        subpaths: vec![Subpath {
            anchors: vec![PathAnchor::corner(x, 100.0), PathAnchor::corner(x + 80.0, 100.0), PathAnchor::corner(x, 180.0)],
            closed: true,
        }],
        fill: Some(PathFill { color: [0.5, 0.5, 0.5], opacity: 1.0, ..Default::default() }),
        stroke: Some(PathStroke { kind: Some(StrokeKind::Plain), size: 2.0, opacity: 1.0, ..Default::default() }),
        ..Default::default()
    };
    let red = onepaint_color::Rgba { r: 1.0, g: 0.0, b: 0.0, a: 1.0 };
    // Two vector layers: the second one will be locked.
    h.state_mut().session.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let other = h.state().session.active().to_string();
    h.state_mut().session.execute(Command::SetPathObjects { id: other.clone(), specs: vec![sq(400.0)], tree: None, live: false }).unwrap();
    h.state_mut().session.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let id = h.state().session.active().to_string();
    h.state_mut()
        .session
        .execute(Command::SetPathObjects { id: id.clone(), specs: vec![sq(100.0), sq(250.0)], tree: None, live: false })
        .unwrap();
    h.state_mut().session.execute(Command::SetColor { rgba: red }).unwrap();
    h.state_mut().set_tool(Tool::SelectShape);
    {
        let app = h.state_mut();
        app.canvas.vector.sync(&app.session);
        app.canvas.vector.select(&id, vec![0]);
    }
    let toast = |h: &Harness<'_, App>| h.state().toast.as_ref().map(|t| t.0.clone()).unwrap_or_default();
    let fill = |h: &Harness<'_, App>, l: &str, i: usize| h.state().session.paths(l)[i].fill.clone().unwrap_or_default();

    // The Path menu opens the panel; New links the selection's fill.
    crate::swatches_ui::open(h.state_mut());
    h.run();
    h.get_by_label("New").click();
    h.run();
    let lib = h.state().session.global_swatches();
    assert_eq!(lib.len(), 1);
    assert_eq!((lib[0].name.as_str(), lib[0].color), ("Swatch 1", [1.0, 0.0, 0.0]));
    let sw = lib[0].id.clone();
    assert_eq!((fill(&h, &id, 0).color, fill(&h, &id, 0).swatch.as_deref()), ([1.0, 0.0, 0.0], Some(sw.as_str())));
    assert_eq!(fill(&h, &id, 1).swatch, None);
    assert_eq!(h.state().canvas.vector.sel, [0], "the selection stays");

    // Stroke target, a click on the swatch: square 2's stroke and the other
    // layer's square link too.
    h.state_mut().canvas.vector.select(&id, vec![1]);
    h.get_by_label("Stroke").click();
    h.run();
    crate::swatches_ui::apply(h.state_mut(), &sw, onepaint_engine::vector::swatches::SwatchPart::Stroke, 0.0);
    let st = h.state().session.paths(&id)[1].stroke.clone().unwrap_or_default();
    assert_eq!((st.color, st.swatch.as_deref()), ([1.0, 0.0, 0.0], Some(sw.as_str())));
    {
        let app = h.state_mut();
        let _ = app.session.execute(Command::SetActiveLayer { id: other.clone() });
        app.canvas.vector.sync(&app.session);
        app.canvas.vector.select(&other, vec![0]);
        crate::swatches_ui::apply(app, &sw, onepaint_engine::vector::swatches::SwatchPart::Fill, 0.0);
        let _ = app.session.execute(Command::SetActiveLayer { id: id.clone() });
        app.canvas.vector.sync(&app.session);
    }
    assert_eq!(fill(&h, &other, 0).swatch.as_deref(), Some(sw.as_str()));
    h.state_mut()
        .session
        .execute(Command::SetLayerProps { id: other.clone(), props: LayerProps { locked: Some(true), ..Default::default() } })
        .unwrap();

    // Recolour: both linked parts follow in one undo step; the locked
    // layer keeps its red and says so.
    let n = h.state().session.history_len();
    crate::swatches_ui::recolor(h.state_mut(), &sw, [0.0, 0.0, 1.0], 0.0);
    assert_eq!(h.state().session.history_len(), n + 1, "one step");
    assert_eq!(fill(&h, &id, 0).color, [0.0, 0.0, 1.0]);
    assert_eq!(h.state().session.paths(&id)[1].stroke.as_ref().map(|s| s.color), Some([0.0, 0.0, 1.0]));
    assert_eq!(fill(&h, &other, 0).color, [1.0, 0.0, 0.0]);
    assert!(toast(&h).contains("1 locked layer"), "{}", toast(&h));
    assert_eq!(h.state().session.global_swatches()[0].color, [0.0, 0.0, 1.0]);
    h.state_mut().session.execute(Command::Undo).unwrap();
    assert_eq!(fill(&h, &id, 0).color, [1.0, 0.0, 0.0]);
    assert_eq!(h.state().session.global_swatches()[0].color, [1.0, 0.0, 0.0]);
    h.state_mut().session.execute(Command::Redo).unwrap();

    // Select uses it; Delete keeps the colours, unlinked.
    h.state_mut().canvas.vector.sel.clear();
    crate::swatches_ui::select_users(h.state_mut(), &sw, 0.0);
    assert_eq!(h.state().canvas.vector.sel, [0, 1]);
    crate::swatches_ui::delete(h.state_mut(), &sw);
    assert!(h.state().session.global_swatches().is_empty());
    assert_eq!((fill(&h, &id, 0).color, fill(&h, &id, 0).swatch), ([0.0, 0.0, 1.0], None));
}

#[test]
fn recolour_artwork_previews_and_ok_is_one_step() {
    use onepaint_stroke::bezier::{PathAnchor, PathFill, PathSpec, PathStroke, StrokeKind, Subpath};
    let mut h = harness();
    h.run();
    let shape = |x: f64| PathSpec {
        subpaths: vec![Subpath {
            anchors: vec![PathAnchor::corner(x, 100.0), PathAnchor::corner(x + 80.0, 100.0), PathAnchor::corner(x, 180.0)],
            closed: true,
        }],
        fill: Some(PathFill { color: [1.0, 0.0, 0.0], opacity: 1.0, swatch: Some("S".into()), ..Default::default() }),
        stroke: Some(PathStroke { kind: Some(StrokeKind::Plain), size: 2.0, color: [0.0, 0.0, 1.0], opacity: 1.0, ..Default::default() }),
        ..Default::default()
    };
    // Nothing to recolour on a paint layer.
    crate::recolor_ui::begin(h.state_mut(), 0.0);
    assert!(h.state().recolor.is_none());
    assert!(h.state().toast.as_ref().is_some_and(|t| t.0.contains("vector layer")));
    h.state_mut().session.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let id = h.state().session.active().to_string();
    h.state_mut()
        .session
        .execute(Command::SetPathObjects { id: id.clone(), specs: vec![shape(100.0), shape(300.0)], tree: None, live: false })
        .unwrap();
    let before = h.state().session.paths(&id);
    let n = h.state().session.history_len();
    let fill = |h: &Harness<'_, App>, i: usize| h.state().session.paths(&id)[i].fill.clone().unwrap_or_default();

    // No selection: the whole layer, two colours of two uses each, the
    // darker (blue) first.
    crate::recolor_ui::begin(h.state_mut(), 0.0);
    let rows: Vec<[f32; 3]> = h.state().recolor.as_ref().map(|r| r.rows.iter().map(|r| r.color).collect()).unwrap_or_default();
    assert_eq!(rows, [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0]]);

    // A pick previews on the canvas; Cancel puts it back with no step.
    if let Some(r) = h.state_mut().recolor.as_mut() {
        r.picks.insert([255, 0, 0], [0.5, 0.5, 0.5]);
    }
    for _ in 0..3 {
        h.step();
    }
    assert_eq!(fill(&h, 0).color, [0.5, 0.5, 0.5], "live preview");
    assert_eq!(fill(&h, 1).swatch, None, "a recoloured part leaves its swatch");
    h.get_by_label("Cancel").click();
    for _ in 0..3 {
        h.step();
    }
    assert!(h.state().recolor.is_none());
    assert_eq!(h.state().session.paths(&id), before);
    assert_eq!(h.state().session.history_len(), n, "Cancel leaves no step");

    // A hue turn for all, then OK: one step; Undo restores.
    crate::recolor_ui::begin(h.state_mut(), 0.0);
    if let Some(r) = h.state_mut().recolor.as_mut() {
        r.shift.hue = 120.0;
    }
    for _ in 0..3 {
        h.step();
    }
    h.get_by_label("OK").click();
    for _ in 0..3 {
        h.step();
    }
    assert!(h.state().recolor.is_none());
    assert_eq!(fill(&h, 0).color.map(|v| (v * 255.0).round() as u8), [0, 255, 0]);
    let st = h.state().session.paths(&id)[1].stroke.clone().unwrap_or_default();
    assert_eq!(st.color.map(|v| (v * 255.0).round() as u8), [255, 0, 0]);
    assert_eq!(h.state().session.history_len(), n + 1, "one step");
    h.state_mut().session.execute(Command::Undo).unwrap();
    assert_eq!(h.state().session.paths(&id), before);
}

#[test]
fn the_width_tool_shapes_a_plain_stroke() {
    use onepaint_engine::vector::widths::WidthProfile;
    use onepaint_stroke::bezier::{PathAnchor, PathSpec, PathStroke, StrokeKind, Subpath};
    let mut h = harness();
    h.run();
    h.state_mut().session.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let id = h.state().session.active().to_string();
    let line = PathSpec {
        subpaths: vec![Subpath { anchors: vec![PathAnchor::corner(100.0, 300.0), PathAnchor::corner(500.0, 300.0)], closed: false }],
        stroke: Some(PathStroke { kind: Some(StrokeKind::Plain), size: 10.0, opacity: 1.0, ..Default::default() }),
        ..Default::default()
    };
    h.state_mut().session.execute(Command::SetPathObjects { id: id.clone(), specs: vec![line], tree: None, live: false }).unwrap();
    let at = |h: &Harness<'_, App>, d: [f64; 2]| {
        let (rect, v) = (h.state().canvas.screen_rect, h.state().canvas.view);
        let s = v.doc_to_screen(d);
        pos2(rect.left() + s[0] as f32, rect.top() + s[1] as f32)
    };
    let widths = |h: &Harness<'_, App>| h.state().session.paths(&id)[0].stroke.as_ref().and_then(|s| s.widths.clone());

    key(&mut h, egui::Key::W, egui::Modifiers::SHIFT);
    assert_eq!(h.state().session.tool(), Tool::SelectShape);
    assert!(h.state().canvas.vector.widthing, "Shift+W turns Width on");
    let n = h.state().session.history_len();

    // Drag from the middle of the stroke 30 px out: width ×6 there, one step.
    let (from, to) = (at(&h, [300.0, 300.0]), at(&h, [300.0, 330.0]));
    drag(&mut h, from, to);
    let ws = widths(&h).expect("a width point");
    let mid = ws.iter().find(|p| (p.t - 0.5).abs() < 0.01).expect("at the middle");
    assert!((mid.w - 6.0).abs() < 0.05, "{ws:?}");
    assert_eq!(h.state().session.history_len(), n + 1, "one step");

    // Alt+click the point's dot: gone, an even stroke again.
    click_with(&mut h, from, egui::Modifiers::ALT);
    assert_eq!(widths(&h), None);

    // A press off every stroke says how it works (single steps: a run would
    // wait the toast out).
    let off = at(&h, [300.0, 600.0]);
    h.event(Event::PointerMoved(off));
    h.step();
    press(&mut h, off, true, Default::default());
    press(&mut h, off, false, Default::default());
    h.step();
    assert!(h.state().toast.as_ref().is_some_and(|t| t.0.starts_with("Width:")), "{:?}", h.state().toast);

    // Esc ends Width; Profile… tapers the selected stroke.
    key(&mut h, egui::Key::Escape, egui::Modifiers::NONE);
    assert!(!h.state().canvas.vector.widthing);
    h.state_mut().canvas.vector.select(&id, vec![0]);
    crate::vwidth::apply_profile(h.state_mut(), WidthProfile::TaperBoth, 0.0);
    assert_eq!(widths(&h), WidthProfile::TaperBoth.widths());
    crate::vwidth::apply_profile(h.state_mut(), WidthProfile::Uniform, 0.0);
    assert_eq!(widths(&h), None);
}

#[test]
fn alt_drag_on_a_shape_duplicates_it_rather_than_picking_a_colour() {
    use onepaint_stroke::bezier::{PathAnchor, PathFill, PathSpec, Subpath};
    let mut h = harness();
    h.run();
    h.state_mut().session.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let id = h.state().session.active().to_string();
    let sq = PathSpec {
        subpaths: vec![Subpath {
            anchors: [[100.0, 100.0], [200.0, 100.0], [200.0, 200.0], [100.0, 200.0]]
                .iter()
                .map(|p| PathAnchor::corner(p[0], p[1]))
                .collect(),
            closed: true,
        }],
        fill: Some(PathFill { color: [0.2, 0.6, 0.3], opacity: 1.0, ..Default::default() }),
        ..Default::default()
    };
    h.state_mut().session.execute(Command::SetPathObjects { id: id.clone(), specs: vec![sq], tree: None, live: false }).unwrap();
    h.state_mut().set_tool(Tool::SelectShape);
    let colour = h.state().session.color();
    let at = |h: &Harness<'_, App>, d: [f64; 2]| {
        let (rect, v) = (h.state().canvas.screen_rect, h.state().canvas.view);
        let s = v.doc_to_screen(d);
        pos2(rect.left() + s[0] as f32, rect.top() + s[1] as f32)
    };
    let (pa, pb) = (at(&h, [150.0, 150.0]), at(&h, [150.0, 400.0]));
    let m = egui::Modifiers::ALT;
    h.event(Event::PointerMoved(pa));
    h.step();
    press(&mut h, pa, true, m);
    for i in 1..=10 {
        h.event_modifiers(Event::PointerMoved(pa + (pb - pa) * (i as f32 / 10.0)), m);
        h.step();
    }
    press(&mut h, pb, false, m);
    h.run();
    assert_eq!(h.state().session.paths(&id).len(), 2, "Alt+drag copies the shape");
    assert_eq!(h.state().session.color(), colour, "the eyedropper left it alone");
}

#[test]
fn image_trace_previews_and_places_shapes_on_a_new_layer() {
    use onepaint_engine::vector::image_trace::TraceMode;
    let mut h = harness();
    h.run();
    let toast = |h: &Harness<'_, App>| h.state().toast.as_ref().map(|t| t.0.clone()).unwrap_or_default();
    // An empty paint layer: nothing to trace.
    crate::trace_ui::open(h.state_mut(), 0.0);
    assert!(h.state().trace.is_none());
    assert!(toast(&h).contains("empty"), "{}", toast(&h));
    // A black square on it.
    {
        let s = &mut h.state_mut().session;
        s.execute(Command::SetColor { rgba: onepaint_color::Rgba { r: 0.0, g: 0.0, b: 0.0, a: 1.0 } }).unwrap();
        let c = vec![[200.0, 150.0], [400.0, 150.0], [400.0, 350.0], [200.0, 350.0]];
        s.execute(Command::SelectShape { contours: vec![c], mode: onepaint_selection::Mode::Replace, antialias: false }).unwrap();
        s.execute(Command::FillSelection).unwrap();
        s.execute(Command::Deselect).unwrap();
    }
    let source = h.state().session.active().to_string();
    let n = h.state().session.history_len();
    let layers = h.state().session.doc().layer_ids().len();
    crate::trace_ui::open(h.state_mut(), 0.0);
    assert!(h.state().trace.is_some());
    if let Some(d) = h.state_mut().trace.as_mut() {
        d.opts.mode = TraceMode::Bw;
    }
    // Wait for the preview (a background thread).
    let wait = |h: &mut Harness<'_, App>, done: &dyn Fn(&App) -> bool| {
        for _ in 0..500 {
            h.step();
            if done(h.state()) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let st = h.state().trace.as_ref().map(|d| (d.stats, d.busy(), d.tracing, d.opts));
        panic!("timed out: {st:?} toast {:?}", h.state().toast);
    };
    wait(&mut h, &|a| a.trace.as_ref().is_some_and(|d| d.stats.is_some() && !d.busy()));
    let (shapes, _) = h.state().trace.as_ref().and_then(|d| d.stats).unwrap_or_default();
    assert_eq!(shapes, 1, "one black shape in the preview");
    assert_eq!(h.state().session.history_len(), n, "a preview changes nothing");

    // The preview's frame settles the dialog's layout.
    for _ in 0..3 {
        h.step();
    }
    h.get_by_label("Trace").click();
    wait(&mut h, &|a| a.trace.is_none());
    let s = &h.state().session;
    let t = s.active().to_string();
    assert_ne!(t, source);
    assert!(s.doc().layer(&t).is_some_and(|l| l.name.ends_with("(traced)")));
    assert_eq!(s.paths(&t).len(), 1);
    assert_eq!(s.doc().layer_ids().len(), layers + 1);
    assert_eq!(s.history_len(), n + 1, "one step");
    assert_eq!(h.state().settings.image_trace.mode, TraceMode::Bw, "the options are remembered");
    // A vector layer can't be traced.
    crate::trace_ui::open(h.state_mut(), 0.0);
    assert!(h.state().trace.is_none());
}

#[test]
fn image_trace_centre_line_turns_a_drawn_bar_into_one_stroke() {
    use onepaint_engine::vector::image_trace::TraceMode;
    // happypaint v0.252.13: Image Trace ▸ Centre line.
    let mut h = harness();
    h.run();
    {
        let s = &mut h.state_mut().session;
        s.execute(Command::SetColor { rgba: onepaint_color::Rgba { r: 0.0, g: 0.0, b: 0.0, a: 1.0 } }).unwrap();
        let c = vec![[200.0, 300.0], [800.0, 300.0], [800.0, 316.0], [200.0, 316.0]];
        s.execute(Command::SelectShape { contours: vec![c], mode: onepaint_selection::Mode::Replace, antialias: false }).unwrap();
        s.execute(Command::FillSelection).unwrap();
        s.execute(Command::Deselect).unwrap();
    }
    crate::trace_ui::open(h.state_mut(), 0.0);
    for _ in 0..3 {
        h.step();
    }
    h.get_by_label("Centre line").click();
    let wait = |h: &mut Harness<'_, App>, done: &dyn Fn(&App) -> bool| {
        for _ in 0..500 {
            h.step();
            if done(h.state()) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("timed out");
    };
    wait(&mut h, &|a| a.trace.as_ref().is_some_and(|d| d.opts.mode == TraceMode::Centerline && d.stats.is_some() && !d.busy()));
    assert_eq!(h.state().trace.as_ref().and_then(|d| d.stats).map(|s| s.0), Some(1), "one line in the preview");
    for _ in 0..3 {
        h.step();
    }
    h.get_by_label("Trace").click();
    wait(&mut h, &|a| a.trace.is_none());
    let s = &h.state().session;
    let specs = s.paths(s.active());
    assert_eq!(specs.len(), 1);
    let st = specs[0].stroke.as_ref().unwrap();
    assert!(specs[0].fill.is_none() && !specs[0].subpaths[0].closed);
    assert!((14.0..=18.0).contains(&st.size), "as wide as the bar: {}", st.size);
    let a = &specs[0].subpaths[0].anchors;
    assert!(a.iter().all(|p| (p.y - 308.0).abs() < 1.5), "along its middle");
}

#[test]
fn the_appearance_panel_stacks_paints_and_effects() {
    use onepaint_stroke::bezier::{AppearanceEntry, PathAnchor, PathFill, PathSpec, PathStroke, StrokeKind, Subpath};
    use onepaint_stroke::effects::ShapeEffect;
    let mut h = harness();
    h.run();
    let sq = |x: f64| PathSpec {
        subpaths: vec![Subpath {
            anchors: vec![PathAnchor::corner(x, 100.0), PathAnchor::corner(x + 80.0, 100.0), PathAnchor::corner(x, 180.0)],
            closed: true,
        }],
        fill: Some(PathFill { color: [0.5, 0.5, 0.5], opacity: 1.0, ..Default::default() }),
        stroke: Some(PathStroke { kind: Some(StrokeKind::Plain), size: 2.0, opacity: 1.0, ..Default::default() }),
        ..Default::default()
    };
    h.state_mut().session.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let id = h.state().session.active().to_string();
    h.state_mut()
        .session
        .execute(Command::SetPathObjects { id: id.clone(), specs: vec![sq(100.0), sq(250.0)], tree: None, live: false })
        .unwrap();
    h.state_mut().session.execute(Command::SetColor { rgba: onepaint_color::Rgba { r: 0.0, g: 0.0, b: 1.0, a: 1.0 } }).unwrap();
    h.state_mut().set_tool(Tool::SelectShape);
    {
        let app = h.state_mut();
        app.canvas.vector.sync(&app.session);
        app.canvas.vector.select(&id, vec![0]);
    }
    let spec = |h: &Harness<'_, App>, i: usize| h.state().session.paths(&id)[i].clone();
    let n = h.state().session.history_len();

    crate::appearance_ui::open(h.state_mut());
    h.run();
    h.get_by_label("Shape’s fill & stroke");
    // + Stroke: a 4 px blue stroke on top, one step, only on the selection.
    h.get_by_label("+ Stroke").click();
    h.run();
    let st = spec(&h, 0).appearance.unwrap_or_default();
    assert_eq!(st.len(), 2, "{st:?}");
    assert!(matches!(&st[0], AppearanceEntry::Base));
    assert!(matches!(&st[1], AppearanceEntry::Stroke { stroke, hidden: false } if stroke.size == 4.0 && stroke.color == [0.0, 0.0, 1.0]));
    assert!(spec(&h, 1).appearance.is_none());
    assert_eq!(h.state().session.history_len(), n + 1);
    // Down: the new stroke goes under the shape's own paint.
    h.get_all_by_label("Down").next().unwrap().click();
    h.run();
    let st = spec(&h, 0).appearance.unwrap_or_default();
    assert!(matches!((&st[0], &st[1]), (AppearanceEntry::Stroke { .. }, AppearanceEntry::Base)), "{st:?}");
    // Hide it.
    h.get_by_label("Hide").click();
    h.run();
    assert!(matches!(&spec(&h, 0).appearance.unwrap_or_default()[0], AppearanceEntry::Stroke { hidden: true, .. }));
    // Effects: + Shadow and + Roughen, one each.
    // (The window scrolls: Effects sit below the stack.)
    let click = |h: &mut Harness<'_, App>, label: &str| {
        h.get_by_label(label).scroll_to_me();
        h.run();
        h.get_by_label(label).click();
        h.run();
    };
    click(&mut h, "+ Shadow");
    click(&mut h, "+ Roughen");
    let fx = spec(&h, 0).effects.unwrap_or_default();
    assert!(matches!(&fx[..], [ShapeEffect::Shadow { dx: 7.0, dy: 7.0, .. }, ShapeEffect::Roughen { size: 5.0, .. }]), "{fx:?}");
    assert_eq!(h.state().session.history_len(), n + 5, "one step each");
    // Show the stroke again, then Expand: one shape per paint (a hidden
    // one would be left out), the roughen made real, the shadow dropped.
    click(&mut h, "Show");
    click(&mut h, "Expand");
    let specs = h.state().session.paths(&id);
    assert_eq!(specs.len(), 3, "the stroke, the own paint, the other shape");
    assert!(specs.iter().all(|s| s.appearance.is_none() && s.effects.is_none()), "{specs:?}");
    assert_eq!(specs[0].fill, None);
    assert_eq!(specs[0].stroke.as_ref().map(|s| s.size), Some(4.0));
    assert_eq!(h.state().canvas.vector.sel, vec![0, 1]);
    // Undo walks back one step at a time.
    h.state_mut().session.execute(Command::Undo).unwrap();
    assert_eq!(h.state().session.paths(&id).len(), 2);
    assert_eq!(spec(&h, 0).effects.map(|e| e.len()), Some(2));

    // A Puppet Warp from a newer happypaint is listed, and doesn't pass for a roughen.
    let mut s = sq(100.0);
    s.effects = serde_json::from_value(serde_json::json!([{ "kind": "puppet" }, { "kind": "repeat" }])).ok();
    h.state_mut().session.execute(Command::SetPathObjects { id: id.clone(), specs: vec![s], tree: None, live: false }).unwrap();
    {
        let app = h.state_mut();
        app.canvas.vector.sync(&app.session);
        app.canvas.vector.select(&id, vec![0]);
    }
    h.run();
    h.get_by_label("Puppet Warp (not shown here)");
    click(&mut h, "+ Roughen");
    assert_eq!(spec(&h, 0).effects.map(|e| e.len()), Some(3));
    // What the roughen's Delete does (the task bar has a Delete too).
    crate::appearance_ui::change_effect(h.state_mut(), crate::appearance_ui::Fx::Roughen, false, 0.0, |_| false);
    let fx = spec(&h, 0).effects.unwrap_or_default();
    assert!(matches!(&fx[..], [ShapeEffect::Other(_), ShapeEffect::Other(_)]), "only the roughen was deleted: {fx:?}");
}

/// Units (happypaint v0.252.0): View ▸ Units ▸ mm shows the transform
/// fields in millimetres at the drawing's DPI, and a typed number may name
/// its own unit.
#[test]
fn the_transform_fields_show_and_take_mm_and_inches() {
    use crate::workspace::Workspace;
    let mut h = harness_sized(1400.0, 900.0);
    h.run();
    let spin = egui::accesskit::Role::SpinButton;
    let app = h.state_mut();
    app.workspaces.set(Workspace::Pro, &mut app.layout, 1400.0).unwrap();
    let s = &mut h.state_mut().session;
    s.execute(Command::AddLayer).unwrap();
    let poly = onepaint_selection::rect_polygon([100.0, 100.0], [300.0, 200.0]);
    s.execute(Command::SelectShape { contours: vec![poly], mode: onepaint_selection::Mode::Replace, antialias: false }).unwrap();
    s.execute(Command::FillSelection).unwrap();
    s.execute(Command::Deselect).unwrap();
    let dpi = s.doc().dpi;
    h.state_mut().set_tool(Tool::Move);
    h.run();
    crate::align_ui::set_units(h.state_mut(), "mm");
    h.run();
    assert_eq!(h.state().session.guides().units, "mm");
    // 200 px wide at the drawing's DPI, shown in mm.
    let w_mm = 200.0 / (dpi / 25.4);
    let shown = egui_kittest::kittest::NodeT::accesskit_node(&h.get_by_role_and_label(spin, "W")).numeric_value().unwrap_or_default();
    assert!((shown - w_mm).abs() < 0.01, "W shows {shown} mm, want {w_mm}");
    // `1in` in a mm field: one inch, whatever the unit.
    type_into(&mut h, spin, "W", "1in");
    let (_, b) = h.state().session.transform_state().unwrap();
    let doc = [f64::from(h.state().session.doc().width), f64::from(h.state().session.doc().height)];
    let at = h.state().settings.transform_ref;
    let f = h.state().canvas.xform.fields_at(doc, b, at);
    assert!((f.w - dpi).abs() < 1e-6, "W is one inch = {dpi} px: {f:?}");
    // The menu lists every unit; px comes back.
    crate::align_ui::set_units(h.state_mut(), "px");
    assert_eq!(h.state().session.guides().units, "px");
}

/// Transform Each (happypaint v0.252.0): each shape about its own centre;
/// OK is one step, Copy keeps the originals, Cancel puts them back.
#[test]
fn transform_each_scales_each_shape_about_its_own_centre() {
    use onepaint_stroke::bezier::{PathAnchor, PathFill, PathSpec, Subpath, bounds};
    let mut h = harness();
    h.run();
    let sq = |x: f64| PathSpec {
        subpaths: vec![Subpath {
            anchors: vec![
                PathAnchor::corner(x, 100.0),
                PathAnchor::corner(x + 100.0, 100.0),
                PathAnchor::corner(x + 100.0, 200.0),
                PathAnchor::corner(x, 200.0),
            ],
            closed: true,
        }],
        fill: Some(PathFill { color: [0.5, 0.5, 0.5], opacity: 1.0, ..Default::default() }),
        ..Default::default()
    };
    h.state_mut().session.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let id = h.state().session.active().to_string();
    h.state_mut()
        .session
        .execute(Command::SetPathObjects { id: id.clone(), specs: vec![sq(100.0), sq(400.0)], tree: None, live: false })
        .unwrap();
    h.state_mut().set_tool(Tool::SelectShape);
    {
        let app = h.state_mut();
        app.canvas.vector.sync(&app.session);
        app.canvas.vector.select(&id, vec![0, 1]);
    }
    let bx = |h: &Harness<'_, App>, i: usize| bounds(std::slice::from_ref(&h.state().session.paths(&id)[i])).unwrap();
    let n = h.state().session.history_len();

    // Cancel: the preview goes, nothing is left behind.
    crate::each_ui::begin(h.state_mut(), 0.0);
    assert_eq!(h.state().each.as_ref().map(crate::each_ui::Each::objects), Some(2));
    if let Some(e) = h.state_mut().each.as_mut() {
        (e.opts.scale_x, e.opts.scale_y) = (50.0, 50.0);
    }
    h.run();
    assert_eq!(bx(&h, 0), [125.0, 125.0, 50.0, 50.0], "previewed about its own centre");
    h.get_by_label("Cancel").click();
    h.run();
    assert!(h.state().each.is_none());
    assert_eq!(bx(&h, 0), [100.0, 100.0, 100.0, 100.0]);
    assert_eq!(h.state().session.paths(&id).len(), 2);

    // OK: one step; the options are remembered.
    crate::each_ui::begin(h.state_mut(), 0.0);
    if let Some(e) = h.state_mut().each.as_mut() {
        (e.opts.scale_x, e.opts.scale_y) = (50.0, 50.0);
    }
    h.run();
    h.get_by_label("OK").click();
    h.run();
    assert_eq!(bx(&h, 0), [125.0, 125.0, 50.0, 50.0]);
    assert_eq!(bx(&h, 1), [425.0, 125.0, 50.0, 50.0]);
    assert_eq!(h.state().session.history_len(), n + 1, "one step for the scale");
    assert_eq!(h.state().settings.transform_each.scale_x, 50.0);
    h.state_mut().session.execute(Command::Undo).unwrap();
    assert_eq!(bx(&h, 0), [100.0, 100.0, 100.0, 100.0], "one undo puts it back");

    // Copy: the originals stay, the copies go on top, selected.
    crate::each_ui::begin(h.state_mut(), 0.0);
    if let Some(e) = h.state_mut().each.as_mut() {
        e.opts = Default::default();
        e.opts.move_x = 10.0;
    }
    h.run();
    h.get_by_label("Copy").click();
    h.run();
    let specs = h.state().session.paths(&id);
    assert_eq!(specs.len(), 4);
    assert_eq!(bx(&h, 0), [100.0, 100.0, 100.0, 100.0]);
    assert_eq!(bx(&h, 2), [110.0, 100.0, 100.0, 100.0]);
    assert_eq!(h.state().canvas.vector.sel, vec![2, 3]);
    let ids: std::collections::HashSet<_> = specs.iter().filter_map(|s| s.id.clone()).collect();
    assert!(ids.len() == 4 || specs.iter().all(|s| s.id.is_none()), "copies get their own ids: {ids:?}");
}

#[test]
fn a_narrow_dock_is_drawn_wide_enough_for_its_panels() {
    // happypaint v0.253.8: at the 190 px minimum the Brushes panel lost its
    // Export button off the dock's edge. The dock is drawn as wide as its
    // content needs; the stored width stays the user's.
    let mut h = harness_sized(1400.0, 900.0);
    h.run();
    let l = &mut h.state_mut().layout;
    l.set_placement(PanelId::Brush, Placement::Dock { side: DockSide::Left }, None);
    l.set_open(PanelId::Brush, true);
    l.width = [crate::layout::DOCK_MIN_W; 2];
    h.run();
    let export = h.get_by_label("Export brush…").rect();
    let shown = dock::rendered_width(h.state(), DockSide::Left);
    assert!(shown > crate::layout::DOCK_MIN_W, "drawn wider: {shown}");
    assert_eq!(h.state().layout.width[0], crate::layout::DOCK_MIN_W, "the stored width is kept");
    let edge = h.state().canvas.stage.left();
    assert!(export.right() <= edge, "Export brush… {export:?} inside the dock (edge {edge})");
    // Without the wide panel the dock goes back to the user's width.
    h.state_mut().layout.set_open(PanelId::Brush, false);
    h.run();
    assert_eq!(dock::rendered_width(h.state(), DockSide::Left), crate::layout::DOCK_MIN_W);
}

#[test]
fn dock_fits_every_panel() {
    // Each panel docked alone in a dock stored at the narrowest width: drawn
    // at its `dock_min_width`, nothing runs past the edge. Fails when a
    // panel gains a control; raise its entry in `PanelId::dock_min_width`.
    for id in PanelId::ALL {
        for layers in [false, true] {
            let mut h = harness_sized(1400.0, 900.0);
            h.run();
            if layers {
                let s = &mut h.state_mut().session;
                s.execute(Command::AddGroup).unwrap();
                s.execute(Command::AddLayer).unwrap();
                s.execute(Command::CreateVectorLayer { name: None }).unwrap();
            }
            for other in PanelId::ALL {
                dock::set_panel_open(h.state_mut(), other, false);
            }
            let l = &mut h.state_mut().layout;
            l.set_placement(id, Placement::Dock { side: DockSide::Right }, None);
            l.width = [crate::layout::DOCK_MIN_W; 2];
            dock::set_panel_open(h.state_mut(), id, true);
            for _ in 0..10 {
                h.step();
            }
            assert_eq!(dock::rendered_width(h.state(), DockSide::Right), id.dock_min_width());
            assert_eq!(h.state().dock.need_of(id), None, "{id:?} (layers: {layers}) runs past a {} px dock", id.dock_min_width());
        }
    }
}

#[test]
fn transform_again_repeats_an_alt_drag_copy_and_select_same_finds_the_fills() {
    // happypaint v0.252.11 (vector-repeat-same-2026-12-20).
    use onepaint_stroke::bezier::{PathAnchor, PathFill, PathSpec, Subpath};
    let mut h = harness();
    h.run();
    h.state_mut().settings.smart_guides = false;
    h.state_mut().session.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let vid = h.state().session.active().to_string();
    let sq = |x: f64, color: [f32; 3]| PathSpec {
        subpaths: vec![Subpath {
            anchors: [[x, 500.0], [x + 200.0, 500.0], [x + 200.0, 700.0], [x, 700.0]]
                .iter()
                .map(|p| PathAnchor::corner(p[0], p[1]))
                .collect(),
            closed: true,
        }],
        fill: Some(PathFill { color, opacity: 1.0, ..Default::default() }),
        ..Default::default()
    };
    let (blue, red) = ([0.2, 0.4, 0.8], [0.9, 0.1, 0.1]);
    let specs = vec![sq(120.0, blue), sq(1500.0, red)];
    h.state_mut().session.execute(Command::SetPathObjects { id: vid.clone(), specs, tree: None, live: false }).unwrap();
    key(&mut h, egui::Key::V, egui::Modifiers::NONE);
    let at = |h: &Harness<'_, App>, d: [f64; 2]| {
        let (rect, v) = (h.state().canvas.screen_rect, h.state().canvas.view);
        let s = v.doc_to_screen(d);
        pos2(rect.left() + s[0] as f32, rect.top() + s[1] as f32)
    };
    let left = |h: &Harness<'_, App>| -> Vec<f64> { h.state().session.paths(&vid).iter().map(|s| s.subpaths[0].anchors[0].x).collect() };
    h.state_mut().canvas.vector.select(&vid, vec![0]);
    h.run();

    // Ctrl+D before any transform: nothing to repeat, nothing changes.
    key(&mut h, egui::Key::D, egui::Modifiers::COMMAND);
    assert_eq!(left(&h).len(), 2);

    // Alt+drag 250 px right: a copy, selected.
    let (a, b) = (at(&h, [220.0, 600.0]), at(&h, [470.0, 600.0]));
    h.event(Event::PointerMoved(a));
    h.step();
    let alt = egui::Modifiers::ALT;
    h.event_modifiers(Event::PointerButton { pos: a, button: PointerButton::Primary, pressed: true, modifiers: alt }, alt);
    h.step();
    for i in 1..=10 {
        h.event_modifiers(Event::PointerMoved(a + (b - a) * (i as f32 / 10.0)), egui::Modifiers::ALT);
        h.step();
    }
    h.event_modifiers(Event::PointerButton { pos: b, button: PointerButton::Primary, pressed: false, modifiers: alt }, alt);
    h.run();
    let x = left(&h);
    assert_eq!(x.len(), 3);
    assert!((x[2] - 370.0).abs() < 0.5, "the copy 250 px along: {x:?}");
    assert_eq!(h.state().canvas.vector.sel, [2]);

    // Ctrl+D twice: two more copies, evenly spaced, the newest selected.
    key(&mut h, egui::Key::D, egui::Modifiers::COMMAND);
    key(&mut h, egui::Key::D, egui::Modifiers::COMMAND);
    let x = left(&h);
    assert_eq!(x.len(), 5, "{x:?}");
    assert!((x[3] - 620.0).abs() < 0.5 && (x[4] - 870.0).abs() < 0.5, "{x:?}");
    assert_eq!(h.state().canvas.vector.sel, [4]);

    // Select Same ▸ Fill colour: every blue square, not the red one.
    crate::vagain::select_same_as(h.state_mut(), onepaint_engine::vector::select_same::SameKind::Fill, 0.0);
    assert_eq!(h.state().canvas.vector.sel, [0, 2, 3, 4]);
    assert!(h.state().toast.as_ref().is_some_and(|t| t.0 == "4 shapes with the same fill colour"));

    // Outside Select Shape, Ctrl+D deselects as before and copies nothing.
    // (B would only offer a paint layer here, v0.258.5.)
    key(&mut h, egui::Key::H, egui::Modifiers::NONE);
    assert_eq!(h.state().session.tool(), Tool::Hand);
    key(&mut h, egui::Key::D, egui::Modifiers::COMMAND);
    assert_eq!(left(&h).len(), 5);
}

/// Document properties ▸ Pigment mixing (happypaint v0.257.0): new drawings
/// mix by the spectral model, and any drawing switches between the two.
#[test]
fn document_properties_switch_the_pigment_model() {
    use onepaint_color::pigment::PigmentModel;
    let mut h = harness();
    h.run();
    assert_eq!(h.state().session.doc().pigment_model(), PigmentModel::Spectral, "the first drawing");
    h.state_mut().new_document(64, 64);
    assert_eq!(h.state().session.doc().pigment_model(), PigmentModel::Spectral, "a new one");
    h.state_mut().popover = Some(Popover::Paper);
    h.run();
    for (label, model) in [("Classic", PigmentModel::Classic), ("Spectral", PigmentModel::Spectral)] {
        h.get_by_label(label).click();
        h.run();
        assert_eq!(h.state().session.doc().pigment_model(), model);
    }
}

/// happypaint v0.254.0: the Connector joins two shapes, one undo step, and
/// follows them; Alt-click makes a glue point; the bar edits the link.
#[test]
fn a_connector_joins_two_shapes_and_follows() {
    use egui::accesskit::Role;
    use onepaint_stroke::connector::ConnectorRoute;
    use onepaint_stroke::shape::ShapeKind;
    let mut h = harness_sized(2200.0, 900.0);
    h.run();
    let c = h.state().canvas.screen_rect.center();
    h.state_mut().set_tool(Tool::Shape);
    h.state_mut().canvas.options.shape_kind = ShapeKind::Connector;
    h.run();
    press(&mut h, c, true, Default::default());
    press(&mut h, c, false, Default::default());
    let toast = h.state().toast.clone().map(|t| t.0).unwrap_or_default();
    assert!(toast.contains("vector layer"), "{toast}");
    h.state_mut().session.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let id = h.state().session.active().to_string();
    h.state_mut().canvas.options.shape_kind = ShapeKind::Rect;
    h.run();
    let (l, r) = (c - vec2(250.0, 0.0), c + vec2(250.0, 0.0));
    for m in [l, r] {
        drag(&mut h, m - vec2(50.0, 30.0), m + vec2(50.0, 30.0));
        h.run();
    }
    h.state_mut().canvas.options.shape_kind = ShapeKind::Connector;
    h.run();
    let n = h.state().session.history_len();
    let edge = l + vec2(50.0, 0.0);
    let far = r - vec2(50.0, 0.0);
    drag(&mut h, edge, far);
    h.run();
    let p = h.state().session.paths(&id);
    assert_eq!((p.len(), h.state().session.history_len()), (3, n + 1), "one undo step");
    let k = p[2].connector.clone().unwrap();
    assert_eq!(k.route, ConnectorRoute::Elbow);
    let ids = [&k.from, &k.to].map(|e| e.as_ref().map(|e| e.id.clone()));
    assert_eq!(ids, [p[0].id.clone(), p[1].id.clone()]);
    // A tap on nothing adds nothing.
    let bare = c + vec2(0.0, 250.0);
    drag(&mut h, bare, bare);
    assert_eq!(h.state().session.history_len(), n + 1);
    // Alt-click on the outline: a glue point, not a picked colour.
    let on = l + vec2(20.0, 30.0);
    press(&mut h, on, true, egui::Modifiers::ALT);
    press(&mut h, on, false, egui::Modifiers::ALT);
    h.run();
    assert_eq!(h.state().session.paths(&id)[0].glue.as_ref().map(Vec::len), Some(1));
    // Move the right shape: the connector's end goes with it, one step.
    h.state_mut().set_tool(Tool::SelectShape);
    h.run();
    let n = h.state().session.history_len();
    let end = |h: &Harness<'_, App>| h.state().session.paths(&id)[2].subpaths[0].anchors.last().map(|a| a.y).unwrap();
    let y = end(&h);
    drag(&mut h, r - vec2(20.0, 30.0), r + vec2(-20.0, 70.0));
    h.run();
    let p = h.state().session.paths(&id);
    let k = p[2].connector.clone().unwrap();
    assert!(end(&h) > y + 50.0, "{y} → {}", end(&h));
    assert!(k.from.is_some() && k.to.is_some(), "still joined after a live drag");
    assert_eq!(h.state().session.history_len(), n + 1);
    // The bar: Jumps, and a label.
    h.state_mut().canvas.vector.select(&id, vec![2]);
    h.run();
    h.get_by_label("Jumps").click();
    h.run();
    h.get_by_role_and_label(Role::TextInput, "Label").focus();
    h.run();
    h.get_by_role_and_label(Role::TextInput, "Label").type_text("Yes");
    h.run();
    key(&mut h, egui::Key::Enter, Default::default());
    h.run();
    let p = h.state().session.paths(&id);
    let k = p[2].connector.clone().unwrap();
    assert!(k.jumps && k.label.is_some_and(|l| l.text == "Yes"));
    assert_eq!(p[3].label_for, p[2].id);
}

/// happypaint v0.256.0: the nib runs down over strokes; the bottle and Q dip.
#[test]
fn dip_ink_runs_down_and_dips() {
    let mut h = harness();
    h.run();
    let ink = onepaint_brush::presets().into_iter().find(|b| onepaint_brush::dip_ink::is_ink_brush(&b.id)).unwrap();
    h.state_mut().session.execute(Command::SetBrushPreset { preset: Box::new(ink) }).unwrap();
    h.run();
    assert!(h.query_by_label("Dip the pen, ink 100%").is_none(), "off by default");
    h.state_mut().settings.dip_ink.on = true;
    h.state_mut().settings.dip_ink.well = true;
    h.run();
    assert!(h.query_by_label("Dip the pen, ink 100%").is_some());
    let c = h.state().canvas.screen_rect.center();
    drag(&mut h, c - vec2(200.0, 0.0), c + vec2(200.0, 0.0));
    h.run();
    let left = h.state().ink.level;
    assert!(left < 1.0, "{left}");
    key(&mut h, egui::Key::Q, Default::default());
    h.run();
    assert_eq!(h.state().ink.level, 1.0);
    // The well: a tap dips and paints nothing; a drag moves it.
    h.state_mut().ink.level = 0.4;
    h.run();
    let n = h.state().session.history_len();
    let w = h.get_by_label("Ink well, ink 40%").rect().center();
    drag(&mut h, w, w);
    h.run();
    assert_eq!(h.state().ink.level, 1.0);
    drag(&mut h, w, w + vec2(60.0, -90.0));
    h.run();
    let at = h.get_by_label("Ink well, ink 100%").rect().center();
    assert!((at - w - vec2(60.0, -90.0)).length() < 2.0, "{w} → {at}");
    assert_eq!(h.state().session.history_len(), n);
    // The eraser never runs dry.
    h.state_mut().set_tool(Tool::Eraser);
    h.run();
    assert!(h.state().session.dip_ink().is_none() && h.query_by_label("Dip the pen, ink 100%").is_none());
}

/// happypaint v0.258.2: Fill ▸ Tone adds a masked screentone layer.
#[test]
fn tone_fill_adds_a_screentone_layer() {
    let mut h = harness();
    h.run();
    h.state_mut().set_tool(Tool::Fill);
    h.run();
    h.get_by_label("Wash").click();
    h.run();
    h.get_by_label("Tone").click();
    h.run();
    let o = h.state().canvas.options;
    assert!(o.fill_tone && !o.fill_wash, "one or the other");
    let layers = |h: &Harness<'_, App>| onepaint_engine::layer_limit::layer_count(&h.state().session.doc().root);
    let (was, n) = (layers(&h), h.state().session.history_len());
    let c = h.state().canvas.screen_rect.center();
    drag(&mut h, c, c);
    h.run();
    assert_eq!((layers(&h), h.state().session.history_len()), (was + 1, n + 1));
}

/// The arrowhead controls set the style new Plain strokes get.
#[test]
fn the_style_bar_sets_arrowheads() {
    use egui::accesskit::Role;
    use onepaint_engine::vector::style::StrokeStyle;
    let mut h = harness_sized(2200.0, 900.0);
    h.run();
    h.state_mut().session.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let id = h.state().session.active().to_string();
    h.state_mut().settings.vector_style.stroke = StrokeStyle::Plain;
    h.state_mut().set_tool(Tool::SelectShape);
    h.run();
    h.get_by_label("Arrows").click();
    h.run();
    let end = h.get_by_role_and_label(Role::ComboBox, "End").rect();
    h.get_by_role_and_label(Role::ComboBox, "End").click();
    h.run();
    crate::tests::click_near(&mut h, "Triangle", end);
    h.run();
    h.state_mut().set_tool(Tool::Shape);
    h.run();
    let c = h.state().canvas.screen_rect.center();
    drag(&mut h, c - vec2(100.0, 0.0), c + vec2(100.0, 40.0));
    h.run();
    let st = h.state().session.paths(&id)[0].stroke.clone().unwrap();
    assert!(st.start_head.is_none() && st.end_head.is_some());
}

/// happypaint v0.256.1: a pencil stroke sounds while it moves and ends on the
/// lift; other brushes, other tools and the setting off are silent.
#[test]
fn drawing_sounds_follow_the_stroke() {
    use crate::sound_ui::Event as E;
    use onepaint_sound::Family;
    let mut h = harness();
    h.run();
    let brush = |h: &mut Harness<'_, App>, id: &str| {
        let preset = Box::new(onepaint_brush::preset(id).unwrap());
        h.state_mut().session.execute(Command::SetBrushPreset { preset }).unwrap();
        h.run();
    };
    brush(&mut h, "pencil");
    let c = h.state().canvas.screen_rect.center();
    let (a, b) = (c - vec2(150.0, 0.0), c + vec2(150.0, 0.0));
    drag(&mut h, a, b);
    assert!(h.state().sound.sent.is_empty(), "off by default");

    h.state_mut().settings.drawing_sounds.on = true;
    drag(&mut h, a, b);
    let sent = std::mem::take(&mut h.state_mut().sound.sent);
    assert!(matches!(sent[..2], [E::Volume(_), E::Begin(Family::Pencil, _)]), "{sent:?}");
    assert!(sent.iter().any(|e| matches!(e, E::Move(p) if p.speed > 0.0)), "{sent:?}");
    assert_eq!(sent.last(), Some(&E::End));
    assert_eq!(sent.iter().filter(|e| **e == E::End).count(), 1);

    brush(&mut h, "hard-round");
    drag(&mut h, a, b);
    brush(&mut h, "pencil");
    h.state_mut().session.execute(Command::SetTool { tool: Tool::Eraser }).unwrap();
    drag(&mut h, a, b);
    assert!(h.state().sound.sent.is_empty(), "{:?}", h.state().sound.sent);
}

#[test]
fn drawing_sounds_have_a_switch_and_a_volume_in_settings() {
    let mut h = harness();
    h.run();
    h.state_mut().popover = Some(Popover::Settings);
    h.run();
    h.state_mut().settings_query = "scratch".into();
    h.run();
    assert_eq!(h.query_all_by_label_contains("Sound volume").count(), 0);
    let at = h.get_by_label("Play sounds").rect().center();
    h.event(Event::PointerMoved(at));
    h.step();
    press(&mut h, at, true, Default::default());
    press(&mut h, at, false, Default::default());
    h.run();
    assert!(h.state().settings.drawing_sounds.on);
    assert!(h.query_all_by_label_contains("Sound volume").count() > 0);
}

/// A long action name wraps in the shortcut list; it used to stretch the
/// dialog over the whole window.
#[test]
fn settings_stay_as_wide_as_their_two_columns() {
    let mut h = harness_sized(1400.0, 800.0);
    h.run();
    h.state_mut().popover = Some(Popover::Settings);
    h.run();
    let left = h.get_by_label("Auto-save").rect().left();
    let right = h.query_all_by_label_contains(" shortcut").map(|n| n.rect().right()).fold(0.0, f32::max);
    assert!(right > left && right - left <= 702.0, "{} px", right - left);
}

/// A vector layer, made active, with the frame that follows it.
pub(crate) fn on_vector_layer(h: &mut Harness<'_, App>) -> String {
    h.state_mut().session.execute(Command::CreateVectorLayer { name: None }).unwrap();
    h.run();
    h.state().session.active().to_string()
}

fn activate(h: &mut Harness<'_, App>, id: &str) {
    h.state_mut().session.execute(Command::SetActiveLayer { id: id.into() }).unwrap();
    h.run();
}

/// The tool dock follows the layer (happypaint v0.259.0,
/// `test-vector-toolbar.mjs` 1–3).
#[test]
fn the_tool_dock_follows_the_layer() {
    let mut h = harness();
    h.run();
    let paint = h.state().session.active().to_string();
    let tool = |h: &Harness<'_, App>| h.state().session.tool();
    assert!(h.query_by_label("Brush (B)").is_some() && h.query_by_label("Vector tools").is_none());

    let vec = on_vector_layer(&mut h);
    assert!(h.query_by_label("Vector tools").is_some(), "the heading");
    for gone in ["Brush (B)", "Eraser (E)", "Smudge (S)", "Mixer brush (Shift+B)", "Fill (G)", "Gradient", "Liquify"] {
        assert!(h.query_by_label(gone).is_none(), "{gone} only paints pixels");
    }
    for kept in [
        "Move / transform the layer (Ctrl+T)",
        "Text (Type tools)",
        "Eyedropper (I)",
        "Rectangle select (M)",
        toolbar::PAN_LABEL,
        "Select shape (Select tools)",
    ] {
        assert!(h.query_by_label(kept).is_some(), "{kept}");
    }
    assert_eq!(tool(&h), Tool::SelectShape, "the Brush gives way");
    activate(&mut h, &paint);
    assert_eq!(tool(&h), Tool::Brush, "and comes back after the dock's own swap");

    activate(&mut h, &vec);
    h.get_by_label("Pen (Draw tools)").click();
    h.run();
    activate(&mut h, &paint);
    assert_eq!(tool(&h), Tool::Pen, "a tool you chose that works on both stays");
    h.state_mut().set_tool(Tool::Brush);
    activate(&mut h, &vec);
    assert_eq!(tool(&h), Tool::Pen, "the vector layer's last tool");

    // Settings ▸ Tool dock follows the layer, off: one dock for every layer.
    h.state_mut().settings.dock_follows_layer = false;
    h.run();
    assert!(h.query_by_label("Brush (B)").is_some() && h.query_by_label("Vector tools").is_none());
}

/// Test 4: a painting shortcut on a vector layer keeps the tool and offers
/// a paint layer; so does a press with a painting tool.
#[test]
fn a_painting_shortcut_on_a_vector_layer_offers_a_paint_layer() {
    let mut h = harness();
    h.run();
    let vec = on_vector_layer(&mut h);
    h.state_mut().set_tool(Tool::Pen);
    h.step();
    let layers = |h: &Harness<'_, App>| h.state().session.doc().root.len();
    let n = layers(&h);
    // Single steps: a run would wait the notice out.
    let b = |h: &mut Harness<'_, App>| {
        h.key_press(egui::Key::B);
        h.step();
        h.step();
    };
    b(&mut h);
    assert_eq!(h.state().session.tool(), Tool::Pen);
    h.get_by_label("New paint layer above").click();
    h.run();
    let app = h.state();
    assert_eq!((app.session.tool(), layers(&h)), (Tool::Brush, n + 1));
    assert!(!app.session.is_path_layer(app.session.active()));
    assert!(app.toast.is_none() && app.dock_offer.is_none());

    // Back on the vector layer its Pen is remembered; convert it this time.
    activate(&mut h, &vec);
    assert_eq!(h.state().session.tool(), Tool::Pen);
    b(&mut h);
    h.get_by_label("Convert to paint").click();
    h.run();
    assert!(!h.state().session.is_path_layer(&vec));
    assert_eq!((h.state().session.tool(), layers(&h)), (Tool::Brush, n + 1));

    // A press on the canvas with a painting tool makes the same offer.
    on_vector_layer(&mut h);
    h.state_mut().set_tool(Tool::Gradient);
    h.step();
    let (c, n) = (h.state().canvas.screen_rect.center(), h.state().session.history_len());
    h.event(Event::PointerMoved(c));
    h.step();
    press(&mut h, c, true, Default::default());
    press(&mut h, c, false, Default::default());
    h.step();
    assert_eq!(h.state().dock_offer.as_ref().map(|o| o.tool), Some(Tool::Gradient));
    assert_eq!(h.state().session.history_len(), n, "nothing painted");
}

/// Test 5: a group's button picks its last tool, a second click lists the
/// group, and the choice becomes the button's face.
#[test]
fn a_tool_group_opens_on_the_second_click() {
    use onepaint_stroke::shape::ShapeKind;
    let mut h = harness();
    h.run();
    on_vector_layer(&mut h);
    let kind = |h: &Harness<'_, App>| (h.state().session.tool(), h.state().canvas.options.shape_kind);
    h.get_by_label("Rectangle (Shapes tools)").click();
    h.run();
    assert_eq!(kind(&h), (Tool::Shape, ShapeKind::Rect));
    assert!(h.query_by_label("Ellipse tool").is_none(), "one click only picks");
    h.get_by_label("Rectangle (Shapes tools)").click();
    h.run();
    h.get_by_label("Ellipse tool").click();
    h.run();
    assert_eq!(kind(&h), (Tool::Shape, ShapeKind::Ellipse));
    assert!(h.query_by_label("Star tool").is_none(), "a choice closes it");
    assert_eq!(h.state().layout.flyouts.get("shapes").map(String::as_str), Some("ellipse"));

    // A right-click opens it from any tool; Esc closes it and nothing else.
    let at = h.get_by_label("Scissors and Knife (Modify tools)").rect().center();
    for pressed in [true, false] {
        h.event(Event::PointerMoved(at));
        h.event(Event::PointerButton { pos: at, button: PointerButton::Secondary, pressed, modifiers: Default::default() });
        h.step();
    }
    h.run();
    assert!(h.query_by_label("Width tool").is_some());
    key(&mut h, egui::Key::Escape, egui::Modifiers::NONE);
    assert!(h.query_by_label("Width tool").is_none());
    assert_eq!(h.state().session.tool(), Tool::Shape);
    // Modify's tools are Select Shape's modes; Select Shape itself ends one.
    h.get_by_label("Scissors and Knife (Modify tools)").click();
    h.step();
    h.step();
    assert!(h.state().session.tool() == Tool::SelectShape && h.state().canvas.vector.cutting);
    h.get_by_label("Select shape (Select tools)").click();
    h.step();
    assert!(!h.state().canvas.vector.cutting);
}

/// Test 6: a finger held on a group's button opens it, and it stays open
/// when the finger lifts.
#[test]
fn a_long_touch_opens_a_tool_group() {
    use egui::{TouchDeviceId, TouchId, TouchPhase};
    let mut h = Harness::builder()
        .with_size(vec2(1200.0, 800.0))
        .with_step_dt(1.0 / 20.0)
        .with_max_steps(400)
        .build_eframe(|cc| App::new(cc, None));
    h.run();
    on_vector_layer(&mut h);
    let pos = h.get_by_label("Rectangle (Shapes tools)").rect().center();
    let touch = |h: &mut Harness<'_, App>, phase, pressed| {
        h.event(Event::Touch { device_id: TouchDeviceId(1), id: TouchId(1), phase, pos, force: None });
        h.event(Event::PointerMoved(pos));
        h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() });
        h.step();
    };
    touch(&mut h, TouchPhase::Start, true);
    for _ in 0..12 {
        h.step();
    }
    assert!(h.query_by_label("Ellipse tool").is_some(), "held");
    touch(&mut h, TouchPhase::End, false);
    h.step();
    assert!(h.query_by_label("Ellipse tool").is_some(), "still open");
}

/// Test 8: the bar under selected shapes; Unite merges them.
#[test]
fn the_task_bar_acts_on_the_selected_shapes() {
    use onepaint_stroke::bezier::{PathAnchor, PathFill, PathSpec, Subpath};
    let mut h = harness();
    h.run();
    let id = on_vector_layer(&mut h);
    let square = |x: f64| PathSpec {
        subpaths: vec![Subpath {
            anchors: [[0.0, 0.0], [200.0, 0.0], [200.0, 200.0], [0.0, 200.0]].map(|[a, b]| PathAnchor::corner(x + a, 300.0 + b)).to_vec(),
            closed: true,
        }],
        fill: Some(PathFill { color: [0.2, 0.5, 0.9], opacity: 1.0, ..Default::default() }),
        ..Default::default()
    };
    let specs = vec![square(500.0), square(600.0)];
    h.state_mut().session.execute(Command::SetPathObjects { id: id.clone(), specs, tree: None, live: false }).unwrap();
    h.run();
    assert!(h.query_by_label("Unite").is_none(), "nothing selected");
    h.state_mut().canvas.vector.select(&id, vec![0]);
    h.run();
    assert!(h.query_by_label("Unite").is_none() && h.query_by_label("Edit shape points").is_some());
    h.state_mut().canvas.vector.select(&id, vec![0, 1]);
    h.run();
    // Under the shapes, on the stage.
    let (bar, stage) = (h.get_by_label("Unite").rect(), h.state().canvas.stage);
    assert!(bar.top() > h.state().canvas.doc_to_win([600.0, 500.0])[1] as f32 && stage.contains_rect(bar), "{bar:?} in {stage:?}");
    // More holds the whole Path menu and Arrange.
    h.get_by_label("More shape actions").click();
    h.run();
    assert!(h.query_by_label("Simplify…").is_some() && h.query_by_label("Send to back").is_some());
    key(&mut h, egui::Key::Escape, egui::Modifiers::NONE);
    h.state_mut().canvas.vector.select(&id, vec![0, 1]);
    h.run();
    h.get_by_label("Unite").click();
    h.run();
    assert_eq!(h.state().session.paths(&id).len(), 1);
    // A mode owns the canvas: no bar.
    h.state_mut().canvas.vector.select(&id, vec![0]);
    h.state_mut().canvas.vector.nodes = true;
    h.run();
    assert!(h.query_by_label("Delete shapes").is_none());
}

/// Curvature: clicks place points, a click on the first closes the curve,
/// and it runs smoothly through every point.
#[test]
fn the_curvature_pen_fits_a_curve_through_the_clicks() {
    use onepaint_stroke::bezier::AnchorKind;
    let mut h = harness();
    h.run();
    let id = on_vector_layer(&mut h);
    crate::tool_flyout::choose(h.state_mut(), crate::tool_flyout::Pick::Curvature, 0.0);
    h.run();
    let click = |h: &mut Harness<'_, App>, d: [f64; 2]| {
        let p = h.state().canvas.doc_to_win(d);
        click_with(h, pos2(p[0] as f32, p[1] as f32), Default::default());
        // Out of the double-click window.
        for _ in 0..4 {
            h.step();
        }
    };
    let pts = [[400.0, 300.0], [700.0, 300.0], [550.0, 600.0]];
    for d in pts {
        click(&mut h, d);
    }
    assert_eq!(h.state().canvas.pen.building.as_ref().map(Vec::len), Some(3));
    assert!(h.state().session.paths(&id).is_empty());
    click(&mut h, pts[0]);
    let specs = h.state().session.paths(&id);
    assert_eq!(specs.len(), 1);
    let sub = &specs[0].subpaths[0];
    assert!(sub.closed && sub.anchors.len() == 3);
    for (a, d) in sub.anchors.iter().zip(pts) {
        assert!(a.kind == AnchorKind::Smooth && a.has_in() && a.has_out());
        assert!((a.x - d[0]).abs() < 2.0 && (a.y - d[1]).abs() < 2.0, "{a:?} at {d:?}");
    }
    // Enter ends an open one.
    click(&mut h, [200.0, 200.0]);
    click(&mut h, [300.0, 250.0]);
    key(&mut h, egui::Key::Enter, egui::Modifiers::NONE);
    let specs = h.state().session.paths(&id);
    assert!(specs.len() == 2 && !specs[1].subpaths[0].closed);
}

/// How long the app would sleep now, once it has had two seconds to settle.
fn idle_sleep(h: &mut Harness<'_, App>) -> std::time::Duration {
    let mut sleep = std::time::Duration::ZERO;
    for _ in 0..120 {
        h.step();
        sleep = h.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        if sleep >= std::time::Duration::from_secs(1) {
            break;
        }
    }
    sleep
}

/// Nothing may ask for frames for ever: a painting app left open must not
/// drain the battery.
#[test]
fn an_idle_window_draws_no_frames() {
    let mut h = harness();
    let mut busy = Vec::new();
    for tool in Tool::ALL {
        h.state_mut().set_tool(tool);
        let sleep = idle_sleep(&mut h);
        if sleep < std::time::Duration::from_secs(1) {
            busy.push(format!("{tool:?}: {sleep:?}"));
        }
    }
    h.state_mut().set_tool(Tool::Brush);
    for p in [
        Popover::Manual,
        Popover::Brushes,
        Popover::Color,
        Popover::NewDoc,
        Popover::Selection,
        Popover::Fill,
        Popover::Adjustments,
        Popover::Filter,
        Popover::Guides,
        Popover::Export,
        Popover::Help,
        Popover::Gallery,
        Popover::Settings,
        Popover::BrushStudio,
        Popover::CommandPalette,
        Popover::Licence,
    ] {
        h.state_mut().popover = Some(p);
        let sleep = idle_sleep(&mut h);
        if sleep < std::time::Duration::from_secs(1) {
            busy.push(format!("{p:?}: {sleep:?}"));
        }
        h.state_mut().popover = None;
    }
    assert!(busy.is_empty(), "these keep drawing: {busy:#?}");
}

/// The selection outline moves only in the window being used.
#[test]
fn the_selection_outline_rests_in_the_background() {
    let mut h = harness();
    h.run();
    h.state_mut().session.execute(Command::SelectAll).unwrap();
    assert!(idle_sleep(&mut h) < std::time::Duration::from_secs(1), "it moves in front");
    h.input_mut().focused = false;
    h.event(Event::WindowFocused(false));
    assert!(idle_sleep(&mut h) >= std::time::Duration::from_secs(1), "it rests behind");
}

/// Moving the pointer or opening a menu redraws the window, not the drawing.
#[test]
fn hovering_does_not_composite_the_drawing_again() {
    let mut h = harness();
    idle_sleep(&mut h);
    let before = h.state().canvas.composite_frames;
    assert!(before > 0, "the first frames composite it");
    for i in 0..40 {
        h.event(Event::PointerMoved(pos2(200.0 + 15.0 * i as f32, 150.0 + 10.0 * i as f32)));
        h.step();
    }
    h.state_mut().popover = Some(Popover::Settings);
    idle_sleep(&mut h);
    assert_eq!(h.state().canvas.composite_frames, before);
    h.state_mut().popover = None;
    drag(&mut h, pos2(500.0, 400.0), pos2(600.0, 420.0));
    assert!(h.state().canvas.composite_frames > before, "a stroke does");
}
