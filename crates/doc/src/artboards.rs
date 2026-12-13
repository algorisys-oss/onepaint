//! Artboards (happypaint `engine/artboards.ts`, spec 66 V5): named
//! rectangles on the canvas, in document px, each exporting as its own
//! file. Kept in `doc.artboards`; their order is the export order.
//!
//! Pure: ids for new or repaired boards come from the caller (`fresh`).

use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Artboard {
    pub id: String,
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// `[x, y, width, height]`.
pub type Rect4 = [f64; 4];

impl Artboard {
    pub fn rect(&self) -> Rect4 {
        [self.x, self.y, self.width, self.height]
    }

    pub fn with_rect(&self, r: Rect4) -> Artboard {
        Artboard { x: r[0], y: r[1], width: r[2], height: r[3], ..self.clone() }
    }
}

/// The smallest side a drawn board gets.
pub const MIN_ARTBOARD: f64 = 8.0;

/// Common sizes (`ARTBOARD_PRESETS`): label, width, height.
pub const ARTBOARD_PRESETS: [(&str, f64, f64); 10] = [
    ("Square post 1080 × 1080", 1080.0, 1080.0),
    ("Portrait post 1080 × 1350", 1080.0, 1350.0),
    ("Story 1080 × 1920", 1080.0, 1920.0),
    ("Phone 390 × 844", 390.0, 844.0),
    ("Tablet 834 × 1194", 834.0, 1194.0),
    ("Desktop 1440 × 1024", 1440.0, 1024.0),
    ("HD 1920 × 1080", 1920.0, 1080.0),
    ("A4 at 150 dpi 1240 × 1754", 1240.0, 1754.0),
    ("A4 at 300 dpi 2480 × 3508", 2480.0, 3508.0),
    ("Icon 512 × 512", 512.0, 512.0),
];

/// "Artboard n", the first n free.
pub fn next_artboard_name(boards: &[Artboard]) -> String {
    let used: HashSet<&str> = boards.iter().map(|b| b.name.as_str()).collect();
    (1..).map(|n| format!("Artboard {n}")).find(|n| !used.contains(n.as_str())).unwrap_or_default()
}

/// The board between two dragged corners, rounded, at least 8 px a side.
pub fn rect_from_corners(a: [f64; 2], b: [f64; 2]) -> Rect4 {
    let (x, y) = (a[0].min(b[0]).round(), a[1].min(b[1]).round());
    [x, y, (a[0].max(b[0]).round() - x).max(MIN_ARTBOARD), (a[1].max(b[1]).round() - y).max(MIN_ARTBOARD)]
}

/// The topmost board under `p`.
pub fn artboard_at(boards: &[Artboard], p: [f64; 2]) -> Option<&Artboard> {
    boards.iter().rev().find(|b| p[0] >= b.x && p[0] <= b.x + b.width && p[1] >= b.y && p[1] <= b.y + b.height)
}

/// The box round every board.
pub fn artboards_bounds(boards: &[Artboard]) -> Option<Rect4> {
    let first = boards.first()?;
    let (mut x0, mut y0, mut x1, mut y1) = (first.x, first.y, first.x + first.width, first.y + first.height);
    for b in boards {
        x0 = x0.min(b.x);
        y0 = y0.min(b.y);
        x1 = x1.max(b.x + b.width);
        y1 = y1.max(b.y + b.height);
    }
    Some([x0, y0, x1 - x0, y1 - y0])
}

/// A canvas resize: new size and where the old content goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CanvasFit {
    pub width: f64,
    pub height: f64,
    pub dx: f64,
    pub dy: f64,
}

/// The canvas cut to the boards plus `margin` all round.
pub fn fit_canvas_to_artboards(boards: &[Artboard], margin: f64) -> Option<CanvasFit> {
    let u = artboards_bounds(boards)?;
    Some(CanvasFit {
        width: (u[2] + margin * 2.0).round(),
        height: (u[3] + margin * 2.0).round(),
        dx: (margin - u[0]).round(),
        dy: (margin - u[1]).round(),
    })
}

/// Where a new board goes: right of the rightmost, tops aligned.
pub fn next_artboard_spot(boards: &[Artboard], width: f64, height: f64, gap: f64) -> Rect4 {
    let Some(right) = boards.iter().reduce(|a, b| if b.x + b.width > a.x + a.width { b } else { a }) else {
        return [0.0, 0.0, width, height];
    };
    [right.x + right.width + gap, right.y, width, height]
}

/// The list with board `id` moved to `index` (clamped); `None` when it is
/// unknown or nothing changes.
pub fn move_artboard(boards: &[Artboard], id: &str, index: i64) -> Option<Vec<Artboard>> {
    let from = boards.iter().position(|b| b.id == id)?;
    let to = index.clamp(0, boards.len() as i64 - 1) as usize;
    if to == from {
        return None;
    }
    let mut next = boards.to_vec();
    let b = next.remove(from);
    next.insert(to, b);
    Some(next)
}

/// Every board moved with the canvas content (a canvas offset).
pub fn shift_artboards(boards: &[Artboard], dx: f64, dy: f64) -> Vec<Artboard> {
    boards.iter().map(|b| Artboard { x: b.x + dx, y: b.y + dy, ..b.clone() }).collect()
}

/// Every board scaled with the canvas (an image resize).
pub fn scale_artboards(boards: &[Artboard], sx: f64, sy: f64) -> Vec<Artboard> {
    boards
        .iter()
        .map(|b| {
            let (x, y) = ((b.x * sx).round(), (b.y * sy).round());
            Artboard {
                x,
                y,
                width: (((b.x + b.width) * sx).round() - x).max(1.0),
                height: (((b.y + b.height) * sy).round() - y).max(1.0),
                ..b.clone()
            }
        })
        .collect()
}

/// Stored boards cleaned: numbers checked and rounded, sides at least 1,
/// duplicate or missing ids replaced, names at most 120 characters.
pub fn sanitize_artboards(raw: Option<&serde_json::Value>, fresh: &mut dyn FnMut() -> String) -> Vec<Artboard> {
    let Some(list) = raw.and_then(|v| v.as_array()) else { return Vec::new() };
    let mut out: Vec<Artboard> = Vec::new();
    let mut ids = HashSet::new();
    for o in list {
        let num = |k: &str| o.get(k).and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())));
        let (Some(x), Some(y), Some(width), Some(height)) = (num("x"), num("y"), num("width"), num("height")) else { continue };
        if ![x, y, width, height].iter().all(|v| v.is_finite()) || width < 1.0 || height < 1.0 {
            continue;
        }
        let mut id = o.get("id").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map_or_else(&mut *fresh, String::from);
        if ids.contains(&id) {
            id = fresh();
        }
        ids.insert(id.clone());
        let name = match o.get("name").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
            Some(n) => n.chars().take(120).collect(),
            None => next_artboard_name(&out),
        };
        out.push(Artboard { id, name, x: x.round(), y: y.round(), width: width.round(), height: height.round() });
    }
    out
}

/// A board's name as a file name: path and space characters become `-`.
pub fn artboard_file_name(name: &str, fallback: &str) -> String {
    let mut s = String::new();
    for c in name.chars() {
        if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '-') || c.is_whitespace() {
            if !s.ends_with('-') {
                s.push('-');
            }
        } else {
            s.push(c);
        }
    }
    let s = s.trim_matches('-');
    if s.is_empty() { fallback.into() } else { s.into() }
}

/// Is the box's centre on the board (what a board move carries)?
pub fn centre_in_board(b: &Artboard, r: Rect4) -> bool {
    let (cx, cy) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    cx >= b.x && cx <= b.x + b.width && cy >= b.y && cy <= b.y + b.height
}

/// An SVG document's root size and view box set to the board.
pub fn crop_svg_to_artboard(svg: &str, r: Rect4) -> String {
    let Some(start) = svg.find("<svg") else { return svg.into() };
    let Some(len) = svg[start..].find('>') else { return svg.into() };
    let root = &svg[start..=start + len];
    let set = |root: &str, attr: &str, value: &str| -> String {
        let key = format!(" {attr}=\"");
        match root.find(&key) {
            Some(i) => {
                let v0 = i + key.len();
                let v1 = root[v0..].find('"').map_or(root.len(), |e| v0 + e);
                format!("{}{}{}", &root[..v0], value, &root[v1..])
            }
            None => root.into(),
        }
    };
    let fmt = |v: f64| if v.fract() == 0.0 { format!("{}", v as i64) } else { format!("{v}") };
    let mut next = set(root, "width", &fmt(r[2]));
    next = set(&next, "height", &fmt(r[3]));
    next = set(&next, "viewBox", &format!("{} {} {} {}", fmt(r[0]), fmt(r[1]), fmt(r[2]), fmt(r[3])));
    format!("{}{}{}", &svg[..start], next, &svg[start + len + 1..])
}

/// A canvas growth that keeps every board on it (`margin` past the edge it
/// crossed); `None` when they all fit. Never shrinks.
pub fn grow_canvas_for(boards: &[Artboard], width: f64, height: f64, margin: f64) -> Option<CanvasFit> {
    let u = artboards_bounds(boards)?;
    let left = if u[0] < 0.0 { -u[0] + margin } else { 0.0 };
    let top = if u[1] < 0.0 { -u[1] + margin } else { 0.0 };
    let right = if u[0] + u[2] > width { u[0] + u[2] - width + margin } else { 0.0 };
    let bottom = if u[1] + u[3] > height { u[1] + u[3] - height + margin } else { 0.0 };
    if left == 0.0 && top == 0.0 && right == 0.0 && bottom == 0.0 {
        return None;
    }
    Some(CanvasFit { width: (width + left + right).round(), height: (height + top + bottom).round(), dx: left.round(), dy: top.round() })
}

/// A full-length guide from board snapping: `X(v)` vertical, `Y(v)`
/// horizontal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BoardLine {
    X(f64),
    Y(f64),
}

/// Which sides a board drag moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoardEdges {
    Move,
    /// A resize: the dragged sides.
    Sides {
        n: bool,
        e: bool,
        s: bool,
        w: bool,
    },
}

/// Snap a moved or resized board to other boxes' edges and centres within
/// `tol`: the snapped rectangle and the lines it met.
pub fn snap_artboard(r: Rect4, others: &[Rect4], tol: f64, edges: BoardEdges) -> (Rect4, Vec<BoardLine>) {
    let xs: Vec<f64> = others.iter().flat_map(|o| [o[0], o[0] + o[2] / 2.0, o[0] + o[2]]).collect();
    let ys: Vec<f64> = others.iter().flat_map(|o| [o[1], o[1] + o[3] / 2.0, o[1] + o[3]]).collect();
    let best = |vals: &[f64], targets: &[f64]| {
        let mut out: Option<(f64, f64)> = None;
        for v in vals {
            for t in targets {
                let d = t - v;
                if d.abs() <= tol && out.is_none_or(|o| d.abs() < o.0.abs()) {
                    out = Some((d, *t));
                }
            }
        }
        out
    };
    let [mut x, mut y, mut w, mut h] = r;
    let mut lines = Vec::new();
    match edges {
        BoardEdges::Move => {
            if let Some((d, t)) = best(&[x, x + w / 2.0, x + w], &xs) {
                x += d;
                lines.push(BoardLine::X(t));
            }
            if let Some((d, t)) = best(&[y, y + h / 2.0, y + h], &ys) {
                y += d;
                lines.push(BoardLine::Y(t));
            }
        }
        BoardEdges::Sides { n, e, s, w: west } => {
            if west && let Some((d, t)) = best(&[x], &xs) {
                x += d;
                w -= d;
                lines.push(BoardLine::X(t));
            }
            if e && let Some((d, t)) = best(&[x + w], &xs) {
                w += d;
                lines.push(BoardLine::X(t));
            }
            if n && let Some((d, t)) = best(&[y], &ys) {
                y += d;
                h -= d;
                lines.push(BoardLine::Y(t));
            }
            if s && let Some((d, t)) = best(&[y + h], &ys) {
                h += d;
                lines.push(BoardLine::Y(t));
            }
        }
    }
    ([x.round(), y.round(), w.round(), h.round()], lines)
}

#[cfg(test)]
mod tests {
    //! Ported from `artboards.test.ts`.
    use super::*;

    fn board(id: &str, name: &str, r: Rect4) -> Artboard {
        Artboard { id: id.into(), name: name.into(), x: r[0], y: r[1], width: r[2], height: r[3] }
    }
    fn a() -> Artboard {
        board("a", "Artboard 1", [0.0, 0.0, 100.0, 50.0])
    }
    fn b() -> Artboard {
        board("b", "Artboard 2", [200.0, 20.0, 80.0, 80.0])
    }

    #[test]
    fn names_rectangles_and_hit_testing() {
        assert_eq!(next_artboard_name(&[a(), b()]), "Artboard 3");
        assert_eq!(next_artboard_name(&[b()]), "Artboard 1");
        assert_eq!(rect_from_corners([50.4, 80.0], [10.0, 10.6]), [10.0, 11.0, 40.0, 69.0]);
        assert_eq!(rect_from_corners([0.0, 0.0], [2.0, 2.0]), [0.0, 0.0, 8.0, 8.0]);
        assert_eq!(artboard_at(&[a(), b()], [210.0, 30.0]).map(|b| b.id.as_str()), Some("b"));
        assert!(artboard_at(&[a(), b()], [150.0, 30.0]).is_none());
    }

    #[test]
    fn bounds_spot_fit_and_grow() {
        assert_eq!(artboards_bounds(&[a(), b()]), Some([0.0, 0.0, 280.0, 100.0]));
        assert_eq!(next_artboard_spot(&[a(), b()], 10.0, 10.0, 100.0), [380.0, 20.0, 10.0, 10.0]);
        assert_eq!(next_artboard_spot(&[], 10.0, 10.0, 100.0), [0.0, 0.0, 10.0, 10.0]);
        assert_eq!(fit_canvas_to_artboards(&[a(), b()], 40.0), Some(CanvasFit { width: 360.0, height: 180.0, dx: 40.0, dy: 40.0 }));
        assert!(fit_canvas_to_artboards(&[], 40.0).is_none());
        assert!(grow_canvas_for(&[a()], 500.0, 500.0, 40.0).is_none());
        let r = a().with_rect([450.0, 0.0, 100.0, 50.0]);
        assert_eq!(grow_canvas_for(&[r], 500.0, 500.0, 40.0), Some(CanvasFit { width: 590.0, height: 500.0, dx: 0.0, dy: 0.0 }));
        let r = a().with_rect([-30.0, -10.0, 100.0, 50.0]);
        assert_eq!(grow_canvas_for(&[r], 500.0, 500.0, 40.0), Some(CanvasFit { width: 570.0, height: 550.0, dx: 70.0, dy: 50.0 }));
    }

    #[test]
    fn shift_scale_and_sanitize() {
        assert_eq!(shift_artboards(&[a()], 5.0, -5.0)[0].rect(), [5.0, -5.0, 100.0, 50.0]);
        assert_eq!(scale_artboards(&[b()], 0.5, 2.0)[0].rect(), [100.0, 40.0, 40.0, 160.0]);
        let mut n = 0;
        let mut fresh = || {
            n += 1;
            format!("new{n}")
        };
        let raw = serde_json::json!([a(), a(), {"x": "bad"}, null, {"x": 1, "y": 2, "width": 3.4, "height": 4, "name": "  "}]);
        let out = sanitize_artboards(Some(&raw), &mut fresh);
        assert_eq!(out.len(), 3);
        assert_ne!(out[1].id, "a");
        assert_eq!((out[2].rect(), out[2].name.as_str()), ([1.0, 2.0, 3.0, 4.0], "Artboard 2"));
        assert!(sanitize_artboards(Some(&serde_json::json!("nope")), &mut fresh).is_empty());
    }

    #[test]
    fn export_helpers() {
        assert_eq!(artboard_file_name("Home / v2", "x"), "Home-v2");
        assert_eq!(artboard_file_name("///", "artboard-1"), "artboard-1");
        let svg = "<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"500\" height=\"400\" viewBox=\"0 0 500 400\">\n<rect width=\"10\" height=\"10\"/></svg>";
        let cut = crop_svg_to_artboard(svg, b().rect());
        assert!(cut.contains("width=\"80\" height=\"80\" viewBox=\"200 20 80 80\""), "{cut}");
        assert!(cut.contains("<rect width=\"10\" height=\"10\"/>"));
        assert!(centre_in_board(&a(), [40.0, 10.0, 10.0, 10.0]));
        assert!(!centre_in_board(&a(), [90.0, 10.0, 40.0, 10.0]));
    }

    #[test]
    fn snapping_boards() {
        let other = [0.0, 0.0, 100.0, 100.0];
        let (r, lines) = snap_artboard([104.0, 47.0, 50.0, 10.0], &[other], 6.0, BoardEdges::Move);
        assert_eq!(r, [100.0, 45.0, 50.0, 10.0]);
        assert_eq!(lines, [BoardLine::X(100.0), BoardLine::Y(50.0)]);
        assert!(snap_artboard([120.0, 300.0, 50.0, 10.0], &[other], 6.0, BoardEdges::Move).1.is_empty());
        let se = BoardEdges::Sides { n: false, e: true, s: true, w: false };
        assert_eq!(snap_artboard([200.0, 0.0, 97.0, 103.0], &[[0.0, 0.0, 300.0, 100.0]], 6.0, se).0, [200.0, 0.0, 100.0, 100.0]);
        let e = BoardEdges::Sides { n: false, e: true, s: false, w: false };
        assert_eq!(snap_artboard([3.0, 0.0, 50.0, 50.0], &[other], 6.0, e).0[0], 3.0);
    }

    #[test]
    fn moving_in_the_list() {
        let c = board("c", "Artboard 3", [400.0, 0.0, 10.0, 10.0]);
        let list = [a(), b(), c];
        let ids = |l: Option<Vec<Artboard>>| l.map(|l| l.iter().map(|b| b.id.clone()).collect::<String>());
        assert_eq!(ids(move_artboard(&list, "a", 2)).as_deref(), Some("bca"));
        assert_eq!(ids(move_artboard(&list, "c", 0)).as_deref(), Some("cab"));
        assert_eq!(ids(move_artboard(&list, "b", 0)).as_deref(), Some("bac"));
        assert_eq!(ids(move_artboard(&list, "a", 9)).as_deref(), Some("bca"));
        assert_eq!(ids(move_artboard(&list, "c", -3)).as_deref(), Some("cab"));
        assert!(move_artboard(&list, "b", 1).is_none());
        assert!(move_artboard(&list, "z", 0).is_none());
    }
}
