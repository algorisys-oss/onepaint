//! The Artboard tool (happypaint `canvas/artboard-tool.ts`, spec 66 V5):
//! drag on the canvas to draw a board, drag one to move it (with the
//! vector shapes whose centre is on it), Alt+drag to duplicate, drag a
//! handle to resize. Boards snap to each other (and to shapes, with smart
//! guides on); one that sticks out grows the canvas. Every board shows as
//! an outline with its name; the canvas around them is dimmed.

use egui::{Color32, Pos2, Stroke, vec2};
use onepaint_doc::artboards::{self, Artboard, BoardEdges, BoardLine, Rect4};
use onepaint_engine::{Command, Session};
use onepaint_stroke::bezier::{Affine, Pt, affine};
use onepaint_ui_kit::Tokens;

/// The handle grab distance, screen px (`HANDLE_PX`).
const HANDLE_PX: f64 = 9.0;
/// Boards snap within this many screen px (`SNAP_PX`).
const SNAP_PX: f64 = 8.0;
/// A press that moves less than this is a click.
const CLICK_PX: f32 = 3.0;
/// A board sticking out grows the canvas this far past it.
const GROW_MARGIN: f64 = 40.0;

/// The tool's state: the picked board, the drag's preview, and the snap
/// lines to draw.
#[derive(Default)]
pub struct Boards {
    pub selected: Option<String>,
    /// The boards as the drag would leave them (committed on release).
    pub preview: Option<Vec<Artboard>>,
    /// A board being drawn.
    pub creating: Option<Rect4>,
    pub lines: Vec<BoardLine>,
    /// Moving a board carries the shapes on it (`happypaint:artboard-move-art`).
    pub move_art: bool,
    /// Boards and shapes snap (smart guides on).
    pub smart: bool,
    /// Raster export size, 1..=3 (`ARTBOARD_SCALES`; 0 reads as 1).
    pub export_scale: u8,
}

impl Boards {
    pub fn scale(&self) -> u8 {
        self.export_scale.clamp(1, 3)
    }
}

/// A file's `@2x` / `@3x` ending for export scale `k` (none at 1×).
pub fn scale_suffix(k: u8) -> String {
    if k > 1 { format!("@{k}x") } else { String::new() }
}

#[derive(Clone, Debug, Default)]
pub enum BDrag {
    #[default]
    Idle,
    Create {
        start: Pt,
        press: Pos2,
    },
    Move {
        id: String,
        grab: Pt,
        base: Vec<Artboard>,
        press: Pos2,
        live: bool,
        copy: bool,
    },
    Resize {
        id: String,
        edges: BoardEdges,
        base: Vec<Artboard>,
    },
}

/// The handles of a board: the four corners and the four side middles.
fn handles(r: Rect4) -> [(BoardEdges, Pt); 8] {
    let [x, y, w, h] = r;
    let e = |n, e, s, w| BoardEdges::Sides { n, e, s, w };
    [
        (e(true, false, false, true), [x, y]),
        (e(true, false, false, false), [x + w / 2.0, y]),
        (e(true, true, false, false), [x + w, y]),
        (e(false, true, false, false), [x + w, y + h / 2.0]),
        (e(false, true, true, false), [x + w, y + h]),
        (e(false, false, true, false), [x + w / 2.0, y + h]),
        (e(false, false, true, true), [x, y + h]),
        (e(false, false, false, true), [x, y + h / 2.0]),
    ]
}

pub fn press(st: &mut Boards, session: &Session, d: Pt, p: Pos2, m: egui::Modifiers, scale: f64) -> BDrag {
    let boards = session.artboards();
    st.lines.clear();
    st.preview = None;
    let r = HANDLE_PX / scale.max(1e-6);
    if let Some(sel) = st.selected.as_ref().and_then(|id| boards.iter().find(|b| b.id == *id))
        && let Some((edges, _)) = handles(sel.rect()).into_iter().find(|(_, q)| (q[0] - d[0]).hypot(q[1] - d[1]) <= r)
    {
        return BDrag::Resize { id: sel.id.clone(), edges, base: boards.clone() };
    }
    if let Some(b) = artboards::artboard_at(&boards, d) {
        st.selected = Some(b.id.clone());
        return BDrag::Move { id: b.id.clone(), grab: d, base: boards.clone(), press: p, live: false, copy: m.alt };
    }
    st.selected = None;
    BDrag::Create { start: d, press: p }
}

/// What boards snap to: the other boards, the page, and (smart guides on)
/// the shapes on visible vector layers.
fn others(session: &Session, base: &[Artboard], skip: &str, smart: bool) -> Vec<Rect4> {
    let doc = session.doc();
    let mut out: Vec<Rect4> = base.iter().filter(|b| b.id != skip).map(Artboard::rect).collect();
    out.push([0.0, 0.0, f64::from(doc.width), f64::from(doc.height)]);
    if smart {
        for (id, specs) in session.vector_layers() {
            if doc.layer(&id).is_some_and(|l| l.visible) {
                out.extend(specs.iter().filter(|s| !s.hidden).filter_map(|s| onepaint_engine::vector::select::geometry_box([s])));
            }
        }
    }
    out
}

pub fn drag(bd: &mut BDrag, st: &mut Boards, session: &Session, d: Pt, p: Pos2, scale: f64) {
    let tol = SNAP_PX / scale.max(1e-6);
    match bd {
        BDrag::Idle => {}
        BDrag::Create { start, press } => {
            st.creating = (p.distance(*press) >= CLICK_PX).then(|| artboards::rect_from_corners(*start, d));
        }
        BDrag::Move { id, grab, base, press, live, copy } => {
            if !*live && p.distance(*press) < CLICK_PX {
                return;
            }
            *live = true;
            let Some(b) = base.iter().find(|b| b.id == *id) else { return };
            let moved = [b.x + d[0] - grab[0], b.y + d[1] - grab[1], b.width, b.height];
            let (r, lines) = artboards::snap_artboard(moved, &others(session, base, id, st.smart), tol, BoardEdges::Move);
            st.lines = lines;
            let mut next = base.clone();
            if *copy {
                let names: Vec<Artboard> = next.clone();
                let mut c = b.with_rect(r);
                c.id = format!("ab-{}", onepaint_doc::new_id());
                c.name = format!("{} copy", b.name);
                if names.iter().any(|n| n.name == c.name) {
                    c.name = artboards::next_artboard_name(&names);
                }
                next.push(c);
            } else if let Some(t) = next.iter_mut().find(|t| t.id == *id) {
                *t = t.with_rect(r);
            }
            st.preview = Some(next);
        }
        BDrag::Resize { id, edges, base } => {
            let Some(b) = base.iter().find(|b| b.id == *id) else { return };
            let BoardEdges::Sides { n, e, s, w } = *edges else { return };
            let (mut x0, mut y0, mut x1, mut y1) = (b.x, b.y, b.x + b.width, b.y + b.height);
            if w {
                x0 = d[0].min(x1 - artboards::MIN_ARTBOARD);
            }
            if e {
                x1 = d[0].max(x0 + artboards::MIN_ARTBOARD);
            }
            if n {
                y0 = d[1].min(y1 - artboards::MIN_ARTBOARD);
            }
            if s {
                y1 = d[1].max(y0 + artboards::MIN_ARTBOARD);
            }
            let (r, lines) = artboards::snap_artboard([x0, y0, x1 - x0, y1 - y0], &others(session, base, id, st.smart), tol, *edges);
            st.lines = lines;
            let mut next = base.clone();
            if let Some(t) = next.iter_mut().find(|t| t.id == *id) {
                *t = t.with_rect(r);
            }
            st.preview = Some(next);
        }
    }
}

/// Commit `next` (one undo step, with `extra` commands), growing the canvas
/// when a board sticks out.
fn commit(session: &mut Session, next: Vec<Artboard>, mut extra: Vec<Command>) {
    let (w, h) = (f64::from(session.doc().width), f64::from(session.doc().height));
    let grow = artboards::grow_canvas_for(&next, w, h, GROW_MARGIN);
    let mut commands = vec![Command::SetArtboards { artboards: next }];
    commands.append(&mut extra);
    if let Some(g) = grow {
        commands.push(Command::ResizeCanvas { width: g.width as u32, height: g.height as u32, dx: g.dx as i32, dy: g.dy as i32 });
    }
    let _ = session.execute(Command::Batch { commands });
}

/// The vector shapes whose centre is on `board`, moved by (dx, dy): one
/// SetPathObjects per layer that has any.
fn carry(session: &Session, board: &Artboard, dx: f64, dy: f64) -> Vec<Command> {
    let m = Affine { e: dx, f: dy, ..Affine::default() };
    let mut out = Vec::new();
    for (id, specs) in session.vector_layers() {
        if !session.is_editable_vector_layer(&id) {
            continue;
        }
        let mut moved = false;
        let next: Vec<_> = specs
            .iter()
            .map(|s| match onepaint_engine::vector::select::geometry_box([s]) {
                Some(b) if artboards::centre_in_board(board, b) => {
                    moved = true;
                    affine(s, &m)
                }
                _ => s.clone(),
            })
            .collect();
        if moved {
            out.push(Command::SetPathObjects { id, specs: next, tree: None, live: false });
        }
    }
    out
}

pub fn release(bd: BDrag, st: &mut Boards, session: &mut Session) {
    let preview = st.preview.take();
    st.lines.clear();
    match bd {
        BDrag::Idle => {}
        BDrag::Create { .. } => {
            let Some(r) = st.creating.take() else { return };
            let mut boards = session.artboards();
            let b = Artboard {
                id: format!("ab-{}", onepaint_doc::new_id()),
                name: artboards::next_artboard_name(&boards),
                x: r[0],
                y: r[1],
                width: r[2],
                height: r[3],
            };
            st.selected = Some(b.id.clone());
            boards.push(b);
            commit(session, boards, Vec::new());
        }
        BDrag::Move { id, base, live: true, copy, .. } => {
            let Some(next) = preview else { return };
            if copy {
                st.selected = next.last().map(|b| b.id.clone());
                commit(session, next, Vec::new());
                return;
            }
            let (Some(a), Some(b)) = (base.iter().find(|b| b.id == id), next.iter().find(|b| b.id == id)) else { return };
            let extra = if st.move_art { carry(session, a, b.x - a.x, b.y - a.y) } else { Vec::new() };
            commit(session, next, extra);
        }
        BDrag::Move { .. } => {}
        BDrag::Resize { .. } => {
            if let Some(next) = preview {
                commit(session, next, Vec::new());
            }
        }
    }
}

/// The boards: the canvas round them dimmed, each outlined with a name tab,
/// the picked one in the accent with handles (Artboard tool), the board
/// being drawn with its size, and snap lines.
pub fn overlay(painter: &egui::Painter, t: &Tokens, st: &Boards, session: &Session, tool: bool, to: &impl Fn(Pt) -> Pos2) {
    let boards = st.preview.clone().unwrap_or_else(|| session.artboards());
    if boards.is_empty() && st.creating.is_none() {
        return;
    }
    let corners = |r: Rect4| [to([r[0], r[1]]), to([r[0] + r[2], r[1]]), to([r[0] + r[2], r[1] + r[3]]), to([r[0], r[1] + r[3]])];
    // Dim the pasteboard: the canvas outside every board.
    if !boards.is_empty() {
        let doc = session.doc();
        let page = [0.0, 0.0, f64::from(doc.width), f64::from(doc.height)];
        let dim = Color32::from_rgba_unmultiplied(40, 40, 48, 70);
        // One mesh, no anti-aliased edges: neighbouring cells leave no seams.
        let mut mesh = egui::Mesh::default();
        for r in outside(page, &boards.iter().map(Artboard::rect).collect::<Vec<_>>()) {
            let base = mesh.vertices.len() as u32;
            for q in corners(r) {
                mesh.colored_vertex(q, dim);
            }
            mesh.add_triangle(base, base + 1, base + 2);
            mesh.add_triangle(base, base + 2, base + 3);
        }
        painter.add(egui::Shape::mesh(mesh));
    }
    let font = onepaint_ui_kit::theme::medium(12.0);
    for b in &boards {
        let picked = tool && st.selected.as_deref() == Some(b.id.as_str());
        let c = corners(b.rect());
        let stroke = if picked { Stroke::new(2.0, t.accent) } else { Stroke::new(1.0, Color32::from_rgba_unmultiplied(30, 30, 36, 190)) };
        painter.add(egui::Shape::closed_line(c.to_vec(), stroke));
        let galley = painter.layout_no_wrap(b.name.clone(), font.clone(), Color32::WHITE);
        let tab = egui::Rect::from_min_size(c[0] - vec2(0.0, 19.0), vec2(galley.size().x + 10.0, 17.0));
        let fill = if picked { t.accent } else { Color32::from_rgba_unmultiplied(40, 40, 48, 210) };
        painter.rect_filled(tab, 4.0, fill);
        painter.galley(tab.min + vec2(5.0, (17.0 - galley.size().y) / 2.0), galley, Color32::WHITE);
        if picked {
            for (_, q) in handles(b.rect()) {
                let r = egui::Rect::from_center_size(to(q), vec2(8.0, 8.0));
                painter.rect_filled(r, 1.0, Color32::WHITE);
                painter.rect_stroke(r, 1.0, Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
            }
        }
    }
    if let Some(r) = st.creating {
        let c = corners(r);
        let pts = [c[0], c[1], c[2], c[3], c[0]];
        painter.add(egui::Shape::dashed_line(&pts, Stroke::new(1.5, t.accent), 5.0, 4.0));
        let label = format!("{} × {}", r[2] as i64, r[3] as i64);
        let galley = painter.layout_no_wrap(label, font, Color32::WHITE);
        let tab = egui::Rect::from_min_size(c[2] + vec2(6.0, 6.0), galley.size() + vec2(10.0, 4.0));
        painter.rect_filled(tab, 4.0, t.accent);
        painter.galley(tab.min + vec2(5.0, 2.0), galley, Color32::WHITE);
    }
    let doc = session.doc();
    let (w, h) = (f64::from(doc.width), f64::from(doc.height));
    for l in &st.lines {
        let (a, b) = match *l {
            BoardLine::X(x) => ([x, 0.0], [x, h]),
            BoardLine::Y(y) => ([0.0, y], [w, y]),
        };
        painter.line_segment([to(a), to(b)], Stroke::new(1.0, t.smart_guide));
    }
}

/// The page minus the boards, as rectangles (a coarse grid cut along every
/// board edge; cells under no board).
fn outside(page: Rect4, boards: &[Rect4]) -> Vec<Rect4> {
    let mut xs = vec![page[0], page[0] + page[2]];
    let mut ys = vec![page[1], page[1] + page[3]];
    for b in boards {
        xs.extend([b[0], b[0] + b[2]]);
        ys.extend([b[1], b[1] + b[3]]);
    }
    let clamp = |v: f64, lo: f64, hi: f64| v.clamp(lo, hi);
    let mut xs: Vec<f64> = xs.into_iter().map(|v| clamp(v, page[0], page[0] + page[2])).collect();
    let mut ys: Vec<f64> = ys.into_iter().map(|v| clamp(v, page[1], page[1] + page[3])).collect();
    xs.sort_by(f64::total_cmp);
    xs.dedup();
    ys.sort_by(f64::total_cmp);
    ys.dedup();
    let mut out = Vec::new();
    for yw in ys.windows(2) {
        // Merge runs of free cells along the row.
        let mut run: Option<f64> = None;
        for xw in xs.windows(2) {
            let (cx, cy) = ((xw[0] + xw[1]) / 2.0, (yw[0] + yw[1]) / 2.0);
            let covered = boards.iter().any(|b| cx > b[0] && cx < b[0] + b[2] && cy > b[1] && cy < b[1] + b[3]);
            match (covered, run) {
                (false, None) => run = Some(xw[0]),
                (true, Some(x0)) => {
                    out.push([x0, yw[0], xw[0] - x0, yw[1] - yw[0]]);
                    run = None;
                }
                _ => {}
            }
        }
        if let (Some(x0), Some(&x1)) = (run, xs.last()) {
            out.push([x0, yw[0], x1 - x0, yw[1] - yw[0]]);
        }
    }
    out
}

// ── The options bar ─────────────────────────────────────────────────────

/// Replace the boards (one undo step), growing the canvas if one sticks out.
fn set(app: &mut crate::App, next: Vec<Artboard>) {
    commit(&mut app.session, next, Vec::new());
}

/// The Artboard tool's bar: the picked board's name, size and preset,
/// Duplicate, Delete, order; New at a preset size; Move art; Fit canvas;
/// Export.
pub fn bar(app: &mut crate::App, ui: &mut egui::Ui, now: f64) {
    use onepaint_ui_kit::inline::{chip, inline_number, menu_dropdown};
    let boards = app.session.artboards();
    let picked = app.canvas.boards.selected.clone().and_then(|id| boards.iter().position(|b| b.id == id));
    let presets: Vec<&str> = artboards::ARTBOARD_PRESETS.iter().map(|p| p.0).collect();
    if let Some(i) = picked {
        let b = boards[i].clone();
        let mut name = app.canvas.boards_name.clone().filter(|(id, _)| *id == b.id).map_or_else(|| b.name.clone(), |(_, n)| n);
        let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(120.0).font(onepaint_ui_kit::theme::medium(12.0)));
        if r.changed() {
            app.canvas.boards_name = Some((b.id.clone(), name.clone()));
        }
        if r.lost_focus() {
            app.canvas.boards_name = None;
            let clean: String = name.trim().chars().take(120).collect();
            if !clean.is_empty() && clean != b.name {
                let mut next = boards.clone();
                next[i].name = clean;
                set(app, next);
            }
        }
        let (mut w, mut h) = (b.width, b.height);
        let wr = inline_number(ui, "W", &mut w, artboards::MIN_ARTBOARD..=16384.0, " px", 0);
        let hr = inline_number(ui, "H", &mut h, artboards::MIN_ARTBOARD..=16384.0, " px", 0);
        if (wr.changed() || hr.changed()) && (w != b.width || h != b.height) {
            let mut next = boards.clone();
            next[i] = b.with_rect([b.x, b.y, w.round(), h.round()]);
            set(app, next);
        }
        if let Some(k) = menu_dropdown(ui, "Size", &presets, None) {
            let (_, pw, ph) = artboards::ARTBOARD_PRESETS[k];
            let mut next = boards.clone();
            next[i] = b.with_rect([b.x, b.y, pw, ph]);
            set(app, next);
        }
        if chip(ui, "Duplicate", false).on_hover_text("A copy of the artboard beside the others").clicked() {
            let mut c = b.with_rect(artboards::next_artboard_spot(&boards, b.width, b.height, 100.0));
            c.id = format!("ab-{}", onepaint_doc::new_id());
            c.name = format!("{} copy", b.name);
            app.canvas.boards.selected = Some(c.id.clone());
            let mut next = boards.clone();
            next.push(c);
            set(app, next);
        }
        if chip(ui, "Delete", false).on_hover_text("Delete the artboard (the art stays)").clicked() {
            app.canvas.boards.selected = None;
            set(app, boards.iter().filter(|x| x.id != b.id).cloned().collect());
        }
        if i > 0
            && chip(ui, "◀", false).on_hover_text("Move earlier in the export order").clicked()
            && let Some(next) = artboards::move_artboard(&boards, &b.id, i as i64 - 1)
        {
            set(app, next);
        }
        if i + 1 < boards.len()
            && chip(ui, "▶", false).on_hover_text("Move later in the export order").clicked()
            && let Some(next) = artboards::move_artboard(&boards, &b.id, i as i64 + 1)
        {
            set(app, next);
        }
    } else {
        ui.label(
            egui::RichText::new("Drag on the canvas to draw an artboard")
                .font(onepaint_ui_kit::theme::medium(12.0))
                .color(Tokens::get(ui.ctx()).fg_muted),
        );
        if let Some(k) = menu_dropdown(ui, "New", &presets, None) {
            let (_, pw, ph) = artboards::ARTBOARD_PRESETS[k];
            let r = artboards::next_artboard_spot(&boards, pw, ph, 100.0);
            let b = Artboard {
                id: format!("ab-{}", onepaint_doc::new_id()),
                name: artboards::next_artboard_name(&boards),
                x: r[0],
                y: r[1],
                width: r[2],
                height: r[3],
            };
            app.canvas.boards.selected = Some(b.id.clone());
            let mut next = boards.clone();
            next.push(b);
            set(app, next);
        }
    }
    let mut move_art = app.settings.artboard_move_art;
    if chip(ui, "Move art", move_art).on_hover_text("Moving an artboard carries the shapes on it").clicked() {
        move_art = !move_art;
        app.settings.artboard_move_art = move_art;
        app.settings.save();
    }
    if !boards.is_empty()
        && chip(ui, "Fit canvas", false).on_hover_text("Fit canvas to artboards (40 px round them)").clicked()
        && let Some(f) = artboards::fit_canvas_to_artboards(&boards, GROW_MARGIN)
    {
        let _ =
            app.session.execute(Command::ResizeCanvas { width: f.width as u32, height: f.height as u32, dx: f.dx as i32, dy: f.dy as i32 });
    }
    if !boards.is_empty() {
        let k = app.canvas.boards.scale();
        if let Some(i) = menu_dropdown(ui, &format!("{k}×"), &["1×", "2×", "3×"], Some(usize::from(k - 1))).map(|i| i as u8 + 1) {
            app.canvas.boards.export_scale = i;
        }
        match menu_dropdown(ui, "Export", &["Artboards as PNG…", "Artboards as JPEG…", "Artboards as SVG…", "Artboards as PDF…"], None)
        {
            Some(0) => crate::artboard_tool::export(app, onepaint_formats::export::ExportFormat::Png, now),
            Some(1) => crate::artboard_tool::export(app, onepaint_formats::export::ExportFormat::Jpeg, now),
            Some(2) => crate::vector_io::export_artboards(app, now),
            Some(3) => crate::vector_io::export_artboards_pdf(app, false, now),
            _ => {}
        }
    }
}

/// Each board's file name (its name made file-safe, `artboard-N` when
/// nothing is left), repeats numbered `-2`, `-3`…
pub fn file_names(boards: &[Artboard]) -> Vec<String> {
    let mut seen: std::collections::HashMap<String, usize> = Default::default();
    boards
        .iter()
        .enumerate()
        .map(|(k, b)| {
            let stem = artboards::artboard_file_name(&b.name, &format!("artboard-{}", k + 1));
            let n = seen.entry(stem.to_lowercase()).or_insert(0);
            *n += 1;
            if *n == 1 { stem } else { format!("{stem}-{n}") }
        })
        .collect()
}

/// File ▸ Export artboards: one file per board into a folder you pick,
/// named after the board.
pub fn export(app: &mut crate::App, format: onepaint_formats::export::ExportFormat, now: f64) {
    use onepaint_formats::export::{ExportFormat, ExportOptions};
    if app.session.artboards().is_empty() {
        app.notify("No artboards to export", now);
        return;
    }
    let Some(dir) = crate::stall::file_dialog().set_title("Export artboards to").pick_folder() else { return };
    let ext = if format == ExportFormat::Jpeg { "jpg" } else { "png" };
    let k = app.canvas.boards.scale();
    let o = ExportOptions { format, scale: f64::from(k), ..Default::default() };
    let suffix = scale_suffix(k);
    match app.session.export_artboards(&o) {
        Ok(files) => {
            let mut written = 0;
            let names = file_names(&files.iter().map(|(b, _)| b.clone()).collect::<Vec<_>>());
            for ((_, bytes), stem) in files.iter().zip(names) {
                if std::fs::write(dir.join(format!("{stem}{suffix}.{ext}")), bytes).is_ok() {
                    written += 1;
                }
            }
            app.notify(format!("Exported {written} artboard{}", if written == 1 { "" } else { "s" }), now);
        }
        Err(e) => app.notify(e.to_string(), now),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn board_file_names_are_safe_and_unique() {
        let b = |name: &str| Artboard { id: name.into(), name: name.into(), x: 0.0, y: 0.0, width: 1.0, height: 1.0 };
        assert_eq!(file_names(&[b("Home / v2"), b("///"), b("Home / v2")]), ["Home-v2", "artboard-2", "Home-v2-2"]);
    }

    #[test]
    fn the_pasteboard_is_the_page_minus_the_boards() {
        let page = [0.0, 0.0, 100.0, 100.0];
        let parts = outside(page, &[[20.0, 20.0, 30.0, 30.0]]);
        let area: f64 = parts.iter().map(|r| r[2] * r[3]).sum();
        assert!((area - (10000.0 - 900.0)).abs() < 1e-9, "{parts:?}");
        assert_eq!(outside(page, &[page]).len(), 0);
    }
}
