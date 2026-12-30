//! Select Shape's modes from the vector toolbox (happypaint v0.259.1,
//! `vselectMode`): Direct and Group select, Lasso, Rotate, Scale and Reflect
//! about a point, Free Transform, Type on a path, and the Smooth, Path
//! Eraser and Join brushes. The geometry is in `onepaint_vector`; the plain
//! selection, moves and handles are in `vselect`.

use crate::App;
use crate::vselect::{DRAG_SLOP, VDrag, VectorState, commit, indices_of, pickable, with_ids};
use egui::{Color32, Pos2, Stroke, Ui, vec2};
use onepaint_engine::vector::path_brushes::{erase_along, join_ends, open_end_near, smooth_along};
use onepaint_engine::vector::transform_tools::{reflect_tool_map, rotate_tool_map, scale_tool_map};
use onepaint_engine::vector::{cut, edit, join, lasso_select, repeat, select};
use onepaint_engine::{Command, Session, Tool};
use onepaint_stroke::bezier::{Affine, PathSpec, Pt};
use onepaint_ui_kit::Tokens;
use std::collections::HashSet;

/// What Select Shape does with a press.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Select,
    /// One click on a shape edits its points.
    Direct,
    /// A click takes one shape inside its group; again, the whole group.
    Group,
    Lasso,
    Rotate,
    Scale,
    Reflect,
    TypePath,
    Smooth,
    Erase,
    Join,
    /// Side handles scale and shear.
    Free,
    /// Drag the points of a grid to bend shapes (`vdistort`).
    Distort,
    /// Click two shapes to blend them (`vblend`).
    Blend,
    /// Pins on shapes bend them (`vpuppet`).
    Puppet,
    /// Selects, and offers live copies of the selection (`vrepeat`).
    Repeat,
}

impl Mode {
    /// Every press is the mode's, so the box's handles would mislead.
    pub fn hides_handles(self) -> bool {
        !matches!(self, Mode::Select | Mode::Direct | Mode::Group | Mode::Free | Mode::Repeat)
    }

    /// The brush's radius, screen px.
    fn radius(self, touch: bool) -> f64 {
        match (self, touch) {
            (Mode::Smooth, false) => 14.0,
            (Mode::Erase, false) => 6.0,
            (Mode::Erase, true) | (Mode::Join, false) => 12.0,
            _ => 22.0,
        }
    }
}

/// A drag in one of the modes.
#[derive(Debug)]
pub enum ToolDrag {
    Lasso {
        pts: Vec<Pt>,
        before: Vec<usize>,
        shift: bool,
    },
    /// Rotate, Scale or Reflect about `origin`.
    Turn {
        mode: Mode,
        origin: Pt,
        start: Pt,
        press: Pos2,
        base: Vec<PathSpec>,
        live: bool,
        /// What the drag reads, shown by the pointer.
        read: String,
    },
    Brush {
        mode: Mode,
        pts: Vec<Pt>,
        /// Screen px.
        radius: f64,
    },
    /// One point of Distort's grid.
    Distort(crate::vdistort::PointDrag),
    /// One pin of a Puppet Warp.
    Puppet(Box<crate::vpuppet::PinDrag>),
}

/// Pick a mode: ends Cut, Width, aiming and Shape Builder.
pub fn set_mode(vs: &mut VectorState, mode: Mode) {
    (vs.cutting, vs.widthing, vs.building, vs.aiming) = (false, false, false, false);
    if vs.mode != mode {
        vs.nodes = false;
        vs.anchors.clear();
        vs.blend = Default::default();
        vs.pin = None;
    }
    vs.mode = mode;
}

/// Select Shape in `mode`; false when the tool is locked (no licence).
pub fn pick(app: &mut App, mode: Mode) -> bool {
    app.set_tool(Tool::SelectShape);
    if app.session.tool() != Tool::SelectShape {
        return false;
    }
    // Take the tool change now: the next frame's sync clears the selection.
    app.canvas.vector.sync(&app.session);
    set_mode(&mut app.canvas.vector, mode);
    true
}

/// V: on a vector layer it selects shapes, as in Illustrator and Figma; with
/// several layers picked they move as one, so it stays Move (v0.259.2).
pub fn key_move(app: &mut App) {
    if app.session.is_path_layer(app.session.active()) && app.layer_picks.len() < 2 {
        pick(app, Mode::Select);
    } else {
        app.set_tool(Tool::Move);
    }
}

/// A: Direct Select; again, Select Shape.
pub fn key_direct(app: &mut App, now: f64) {
    if app.session.tool() != Tool::SelectShape {
        pick(app, Mode::Direct);
        return;
    }
    let direct = crate::tool_flyout::no_mode(app) && app.canvas.vector.mode == Mode::Direct;
    set_mode(&mut app.canvas.vector, if direct { Mode::Select } else { Mode::Direct });
    app.notify(
        if direct {
            "Select Shape — click to select, double-click to edit points"
        } else {
            "Direct Select — click a shape to edit its points"
        },
        now,
    );
}

/// The point Rotate, Scale and Reflect turn about: the one a click set for
/// this selection, else the centre of its box.
fn origin_of(vs: &VectorState, specs: &[PathSpec]) -> Option<Pt> {
    if let Some((layer, sel, p)) = &vs.pivot
        && vs.layer() == Some(layer.as_str())
        && *sel == vs.sel
    {
        return Some(*p);
    }
    let b = select::geometry_box(vs.sel.iter().filter_map(|&i| specs.get(i)))?;
    Some([b[0] + b[2] / 2.0, b[1] + b[3] / 2.0])
}

pub const LOCKED: &str = "Layer is locked";

/// A press in a mode of its own; `None` lets Select Shape have it.
#[allow(clippy::too_many_arguments)]
pub fn press(
    vs: &mut VectorState,
    specs: &[PathSpec],
    pick: &[PathSpec],
    d: Pt,
    p: Pos2,
    shift: bool,
    scale: f64,
    editable: bool,
) -> Option<VDrag> {
    let say = |s: &str| Some(VDrag::Say(s.to_string()));
    let mode = vs.mode;
    match mode {
        // Puppet Warp had the press first (`vselect::press`).
        Mode::Select | Mode::Direct | Mode::Group | Mode::Free | Mode::Puppet | Mode::Repeat => None,
        Mode::Distort => crate::vdistort::press(vs, specs, pick, d, p, scale, editable),
        Mode::Blend => Some(crate::vblend::press(vs, specs, pick, d, scale, editable)),
        Mode::Lasso => {
            let before = vs.sel.clone();
            if !shift {
                vs.sel.clear();
            }
            Some(VDrag::Tool(ToolDrag::Lasso { pts: vec![d], before, shift }))
        }
        Mode::Smooth | Mode::Erase | Mode::Join if !editable => say(LOCKED),
        Mode::Smooth | Mode::Erase | Mode::Join => Some(VDrag::Tool(ToolDrag::Brush { mode, pts: vec![d], radius: mode.radius(vs.touch) })),
        Mode::Rotate | Mode::Scale | Mode::Reflect => {
            if vs.sel.is_empty() {
                let name = match mode {
                    Mode::Rotate => "Rotate",
                    Mode::Scale => "Scale",
                    _ => "Reflect",
                };
                return say(&format!("{name}: select shapes first (Select or Lasso), then drag here"));
            }
            if !editable {
                return say(LOCKED);
            }
            let origin = origin_of(vs, specs)?;
            let base = specs.to_vec();
            Some(VDrag::Tool(ToolDrag::Turn { mode, origin, start: d, press: p, base, live: false, read: String::new() }))
        }
        Mode::TypePath => match select::hit_test(pick, d, 6.0 / scale) {
            Some(i) if specs[i].connector.is_none() => {
                vs.sel = vec![i];
                vs.pending_type = true;
                Some(VDrag::Idle)
            }
            _ => say("Type on a path: click the outline of a shape or a line to put text along it"),
        },
    }
}

/// Group Select's next selection after a click on `hit`.
pub fn group_next(
    vs: &VectorState,
    specs: &[PathSpec],
    pick: &[PathSpec],
    tree: Option<&[onepaint_engine::vector::tree::VectorNode]>,
    hit: usize,
) -> Vec<usize> {
    if !vs.sel.contains(&hit) {
        return vec![hit];
    }
    match edit::group_above(tree, specs, &vs.sel) {
        Some(all) => all.into_iter().filter(|&i| pick.get(i).is_some_and(|s| !s.subpaths.is_empty())).collect(),
        None => vs.sel.clone(),
    }
}

/// `specs` with the selected ones mapped by `m`.
pub fn map_selected(specs: &[PathSpec], sel: &[usize], m: &Affine) -> Vec<PathSpec> {
    specs.iter().enumerate().map(|(i, s)| if sel.contains(&i) { onepaint_stroke::bezier::affine(s, m) } else { s.clone() }).collect()
}

fn far(a: Pt, b: Pt, scale: f64) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1]) * scale
}

pub fn drag(td: &mut ToolDrag, vs: &mut VectorState, session: &mut Session, d: Pt, p: Pos2, shift_held: bool) {
    let id = session.active().to_string();
    match td {
        ToolDrag::Lasso { pts, before, shift } => {
            if pts.last().is_none_or(|q| far(d, *q, vs.snap_scale) < 3.0) {
                return;
            }
            pts.push(d);
            let specs = session.paths(&id);
            let tree = session.vector_tree(&id);
            let pick = pickable(&specs, tree.as_deref());
            let inside: Vec<usize> =
                lasso_select::objects_in_lasso(&pick, pts).into_iter().filter(|&i| !pick[i].subpaths.is_empty()).collect();
            let inside = crate::vselect::whole_units(vs, &specs, tree.as_deref(), inside);
            vs.select(&id, if *shift { [before.clone(), inside].concat() } else { inside });
        }
        ToolDrag::Turn { mode, origin, start, press, base, live, read } => {
            if !*live && p.distance(*press) < DRAG_SLOP {
                return;
            }
            *live = true;
            let map = match mode {
                Mode::Rotate => {
                    let (m, a) = rotate_tool_map(*origin, *start, d, shift_held);
                    *read = format!("{:.1}°", a.to_degrees());
                    m
                }
                Mode::Scale => {
                    let (m, sx, sy) = scale_tool_map(*origin, *start, d, shift_held);
                    *read = format!("{:.0}% × {:.0}%", sx * 100.0, sy * 100.0);
                    m
                }
                _ => {
                    let (m, a) = reflect_tool_map(*origin, d, shift_held);
                    *read = format!("{:.0}°", (-a.to_degrees()).rem_euclid(180.0));
                    m
                }
            };
            vs.drag_map = Some(map);
            commit(session, &id, map_selected(base, &vs.sel, &map), true);
        }
        ToolDrag::Distort(q) => crate::vdistort::drag(q, vs, session, d, p),
        ToolDrag::Puppet(q) => crate::vpuppet::drag(q, vs, session, d, p),
        ToolDrag::Brush { pts, .. } => {
            if pts.last().is_some_and(|q| far(d, *q, vs.snap_scale) >= 2.0) {
                pts.push(d);
            }
        }
    }
}

/// Ends a drag; returns a notice to show.
pub fn release(td: ToolDrag, vs: &mut VectorState, session: &mut Session) -> Option<String> {
    match td {
        ToolDrag::Lasso { .. } => None,
        ToolDrag::Puppet(q) => {
            crate::vpuppet::release(&q, vs, session);
            None
        }
        ToolDrag::Distort(q) => {
            if q.live {
                let _ = session.execute(Command::SealHistory);
            }
            None
        }
        ToolDrag::Turn { live: true, .. } => {
            let _ = session.execute(Command::SealHistory);
            None
        }
        // A click sets the reference point for this selection.
        ToolDrag::Turn { start, .. } => {
            vs.pivot = Some((session.active().to_string(), vs.sel.clone(), start));
            None
        }
        ToolDrag::Brush { mode, pts, radius } => brush(vs, session, mode, &pts, radius),
    }
}

/// Smooth, Path Eraser and Join work on the selection, or on every shape
/// without one. Each stroke is one undo step.
fn brush(vs: &mut VectorState, session: &mut Session, mode: Mode, pts: &[Pt], radius: f64) -> Option<String> {
    let id = session.active().to_string();
    if !session.is_editable_vector_layer(&id) {
        return None;
    }
    let specs = session.paths(&id);
    let pick = pickable(&specs, session.vector_tree(&id).as_deref());
    let had_sel = !vs.sel.is_empty();
    let pool: Vec<usize> = if had_sel { vs.sel.clone() } else { (0..specs.len()).collect() }
        .into_iter()
        .filter(|&i| pick.get(i).is_some_and(|s| !s.subpaths.is_empty()))
        .collect();
    let scale = vs.snap_scale.max(1e-6);
    let r = radius / scale;
    let line = cut::thin_polyline(pts, 0.5 / scale);
    vs.nodes = false;
    let put = |session: &mut Session, vs: &mut VectorState, out: Vec<PathSpec>, picked: &[usize]| {
        let out = with_ids(out);
        let ids: HashSet<String> = picked.iter().filter_map(|&i| out.get(i)?.id.clone()).collect();
        commit(session, &id, out, false);
        let sel = indices_of(session, &id, &ids);
        vs.select(&id, sel);
    };
    match mode {
        Mode::Join => {
            const HOW: &str = "Join: drag from one open end of a path to another (or to the same path’s other end to close it)";
            let ends = || pool.iter().map(|&i| (i, &specs[i]));
            let first = open_end_near(ends(), *pts.first()?, r, None);
            let second = first.and_then(|f| open_end_near(ends(), *pts.last()?, r, Some(f)));
            let (Some(a), Some(b)) = (first, second) else { return Some(HOW.into()) };
            let (gone, made, msg) = if a.index == b.index {
                (vec![a.index], join::close_spec(&specs[a.index]).ok()?, "Closed the path")
            } else {
                // The front shape's style stays.
                let keep = &specs[a.index.max(b.index)];
                (vec![a.index, b.index], join_ends(&specs[a.index], a.at_start, &specs[b.index], b.at_start, keep)?, "Joined")
            };
            let (out, added) = repeat::replace_shapes(&specs, &gone, &[made], true);
            put(session, vs, out, &added);
            Some(msg.into())
        }
        Mode::Smooth => {
            let mut out = specs.clone();
            let mut any = false;
            for &i in &pool {
                if let Some(s) = smooth_along(&specs[i], &line, r, r / 6.0, r / 2.0) {
                    out[i] = s;
                    any = true;
                }
            }
            if !any {
                return Some("Smooth: drag along a path’s outline to smooth it (again for smoother)".into());
            }
            commit(session, &id, out, false);
            None
        }
        _ => {
            let (mut out, mut picked, mut any) = (Vec::with_capacity(specs.len()), Vec::new(), false);
            for (i, s) in specs.iter().enumerate() {
                match pool.contains(&i).then(|| erase_along(s, &line, r)).flatten() {
                    Some(pieces) => {
                        any = true;
                        picked.extend(out.len()..out.len() + pieces.len());
                        out.extend(pieces);
                    }
                    None => out.push(s.clone()),
                }
            }
            if !any {
                return Some("Path Eraser: drag across a path’s outline to erase that part".into());
            }
            put(session, vs, out, if had_sel { &picked } else { &[] });
            None
        }
    }
}

/// A click on an outline with Type on a path: start typing along it.
pub fn finish_type(app: &mut App, now: f64) {
    if std::mem::take(&mut app.canvas.vector.pending_type) {
        crate::text_shapes::type_on_path(app, now);
    }
}

/// The loop, the brush's track, and the point the turn is about.
pub fn overlay(ui: &Ui, vs: &VectorState, vd: &VDrag, specs: &[PathSpec], on_layer: bool, to: &impl Fn(Pt) -> Pos2) {
    let painter = ui.painter();
    let t = Tokens::get(ui.ctx());
    let line = Stroke::new(1.5, t.accent);
    let td = if let VDrag::Tool(td) = vd { Some(td) } else { None };
    match td {
        Some(ToolDrag::Lasso { pts, .. }) if pts.len() > 1 => {
            let mut ring: Vec<Pos2> = pts.iter().map(|q| to(*q)).collect();
            crate::vops::fill_rings(painter, &[ring.clone()], t.accent.gamma_multiply(0.08));
            ring.push(ring[0]);
            painter.add(egui::Shape::dashed_line(&ring, Stroke::new(1.0, t.accent), 5.0, 4.0));
        }
        Some(ToolDrag::Brush { mode, pts, radius }) => {
            let track: Vec<Pos2> = pts.iter().map(|q| to(*q)).collect();
            if *mode == Mode::Join {
                painter.add(egui::Shape::dashed_line(&track, line, 5.0, 4.0));
            } else {
                let c = if *mode == Mode::Erase { t.danger.gamma_multiply(0.35) } else { t.accent.gamma_multiply(0.3) };
                for (y, spans) in track_rows(&track, *radius as f32) {
                    for (x0, x1) in spans {
                        painter.rect_filled(egui::Rect::from_min_max(egui::pos2(x0, y), egui::pos2(x1, y + 1.0)), 0.0, c);
                    }
                }
            }
        }
        _ => {}
    }
    if on_layer && matches!(vs.mode, Mode::Rotate | Mode::Scale | Mode::Reflect) && !vs.sel.is_empty() && crate::tool_flyout::plain(vs) {
        let turning = if let Some(ToolDrag::Turn { origin, .. }) = td { Some(*origin) } else { None };
        let Some(o) = turning.or_else(|| origin_of(vs, specs)) else { return };
        let q = to(o);
        // White under the accent, so it shows on any colour.
        for s in [Stroke::new(4.0, Color32::from_white_alpha(230)), line] {
            painter.circle_stroke(q, 6.0, s);
            painter.line_segment([q - vec2(11.0, 0.0), q + vec2(11.0, 0.0)], s);
            painter.line_segment([q - vec2(0.0, 11.0), q + vec2(0.0, 11.0)], s);
        }
    }
}

/// The row spans a round brush of radius `r` covers along `track`, merged so
/// a track that crosses itself doesn't show darker there.
fn track_rows(track: &[Pos2], r: f32) -> Vec<(f32, Vec<(f32, f32)>)> {
    let ys = track.iter().map(|p| p.y);
    let (y0, y1) = ys.fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), y| (a.min(y), b.max(y)));
    if !y0.is_finite() || y1 - y0 > 8192.0 {
        return Vec::new();
    }
    let mut rows = Vec::new();
    let mut y = (y0 - r).floor();
    while y < y1 + r {
        let cy = y + 0.5;
        let mut spans: Vec<(f32, f32)> = Vec::new();
        for i in 0..track.len().saturating_sub(1).max(1) {
            let (a, b) = (track[i], track[(i + 1).min(track.len() - 1)]);
            let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
            let mut take = |x: f32| (lo, hi) = (lo.min(x), hi.max(x));
            for c in [a, b] {
                let h = r * r - (cy - c.y).powi(2);
                if h >= 0.0 {
                    take(c.x - h.sqrt());
                    take(c.x + h.sqrt());
                }
            }
            let v = b - a;
            if v.length() > 1e-3 {
                let n = vec2(-v.y, v.x).normalized() * r;
                for (p, q) in [(a + n, b + n), (a - n, b - n), (a + n, a - n), (b + n, b - n)] {
                    if (p.y > cy) != (q.y > cy) {
                        take(p.x + (cy - p.y) / (q.y - p.y) * (q.x - p.x));
                    }
                }
            }
            if lo < hi {
                spans.push((lo, hi));
            }
        }
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut merged: Vec<(f32, f32)> = Vec::new();
        for s in spans {
            match merged.last_mut() {
                Some(m) if s.0 <= m.1 => m.1 = m.1.max(s.1),
                _ => merged.push(s),
            }
        }
        rows.push((y, merged));
        y += 1.0;
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn a_brush_track_that_crosses_itself_fills_once() {
        let rows = track_rows(&[pos2(0.0, 0.0), pos2(100.0, 0.0), pos2(50.0, 40.0), pos2(50.0, -40.0)], 6.0);
        let (_, mid) = rows.iter().find(|(y, _)| *y == 0.0).unwrap();
        assert_eq!(mid.len(), 1, "{mid:?}");
        assert!(mid[0].0 < -5.0 && mid[0].1 > 105.0, "{mid:?}");
        // A single press is a dot.
        let dot = track_rows(&[pos2(10.0, 10.0)], 6.0);
        assert_eq!(dot.len(), 12);
    }

    #[test]
    fn modes_that_take_every_press_hide_the_handles() {
        for m in [Mode::Select, Mode::Direct, Mode::Group, Mode::Free, Mode::Repeat] {
            assert!(!m.hides_handles());
        }
        for m in [
            Mode::Lasso,
            Mode::Rotate,
            Mode::Scale,
            Mode::Reflect,
            Mode::TypePath,
            Mode::Smooth,
            Mode::Erase,
            Mode::Join,
            Mode::Blend,
            Mode::Puppet,
        ] {
            assert!(m.hides_handles());
        }
        assert_eq!((Mode::Smooth.radius(false), Mode::Smooth.radius(true)), (14.0, 22.0));
        assert_eq!((Mode::Erase.radius(false), Mode::Erase.radius(true)), (6.0, 12.0));
        assert_eq!((Mode::Join.radius(false), Mode::Join.radius(true)), (12.0, 22.0));
    }
}
