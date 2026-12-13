//! Glyph outlines (happypaint `engine/text/text-outlines.ts` and
//! `outline-paths.ts`, spec 66 V7): a text object as vector shapes, one
//! filled shape per glyph, under them the background and the outline
//! stroke, over them the underline and strikethrough bars. Type on a path
//! is drawn from the same outlines, each glyph turned onto the path.

use crate::on_path::{
    PathAlign, VAlign, align_to_path, nearest_length, path_polyline, place_glyphs, placed_bounds, point_at_length, span_end,
};
use crate::{Align, Fonts, TextRun, TextSpec, balloon::spec_font_size, fonts, hex, make_buffer};
use cosmic_text::Command;
use onepaint_stroke::bezier::{AnchorKind, FillRule, LineCap, LineJoin, PathAnchor, PathFill, PathSpec, PathStroke, StrokeKind, Subpath};

pub type Pt = [f64; 2];

/// Outline commands (y up, at the glyph origin) as closed subpaths
/// through `map` (`outlinePaths`): quadratics raised to cubics, handles
/// relative to their anchors, a contour ending on its start merged into it,
/// smooth points marked.
pub fn commands_to_subpaths(cmds: &[Command], map: &dyn Fn(f64, f64) -> Pt) -> Vec<Subpath> {
    let mut out = Vec::new();
    let mut cur: Vec<PathAnchor> = Vec::new();
    let mut last: Pt = [0.0, 0.0];
    let finish = |cur: &mut Vec<PathAnchor>, out: &mut Vec<Subpath>| {
        let mut a = std::mem::take(cur);
        if a.len() > 1 {
            let (f, l) = (a[0], a[a.len() - 1]);
            if (f.x - l.x).abs() < 1e-9 && (f.y - l.y).abs() < 1e-9 {
                a[0].in_x = l.in_x;
                a[0].in_y = l.in_y;
                a.pop();
            }
        }
        for p in &mut a {
            if p.has_in() && p.has_out() {
                let (i, o) = (p.in_handle(), p.out_handle());
                let (li, lo) = (i[0].hypot(i[1]), o[0].hypot(o[1]));
                let cross = i[0] * o[1] - i[1] * o[0];
                let dot = i[0] * o[0] + i[1] * o[1];
                if li > 0.0 && lo > 0.0 && cross.abs() <= 1e-6 * li * lo && dot < 0.0 {
                    p.kind = AnchorKind::Smooth;
                }
            }
        }
        if a.len() >= 2 {
            out.push(Subpath { anchors: a, closed: true });
        }
    };
    let cubic = |cur: &mut Vec<PathAnchor>, c1: Pt, c2: Pt, p: Pt| {
        if let Some(l) = cur.last_mut() {
            (l.out_x, l.out_y) = (Some(c1[0] - l.x), Some(c1[1] - l.y));
        }
        cur.push(PathAnchor { x: p[0], y: p[1], in_x: Some(c2[0] - p[0]), in_y: Some(c2[1] - p[1]), ..Default::default() });
    };
    for c in cmds {
        match *c {
            Command::MoveTo(v) => {
                finish(&mut cur, &mut out);
                last = map(f64::from(v.x), f64::from(v.y));
                cur.push(PathAnchor::corner(last[0], last[1]));
            }
            Command::LineTo(v) => {
                last = map(f64::from(v.x), f64::from(v.y));
                cur.push(PathAnchor::corner(last[0], last[1]));
            }
            Command::QuadTo(q, v) => {
                let (q, p) = (map(f64::from(q.x), f64::from(q.y)), map(f64::from(v.x), f64::from(v.y)));
                let c1 = [last[0] + 2.0 / 3.0 * (q[0] - last[0]), last[1] + 2.0 / 3.0 * (q[1] - last[1])];
                let c2 = [p[0] + 2.0 / 3.0 * (q[0] - p[0]), p[1] + 2.0 / 3.0 * (q[1] - p[1])];
                cubic(&mut cur, c1, c2, p);
                last = p;
            }
            Command::CurveTo(a, b, v) => {
                let (c1, c2, p) =
                    (map(f64::from(a.x), f64::from(a.y)), map(f64::from(b.x), f64::from(b.y)), map(f64::from(v.x), f64::from(v.y)));
                cubic(&mut cur, c1, c2, p);
                last = p;
            }
            Command::Close => finish(&mut cur, &mut out),
        }
    }
    finish(&mut cur, &mut out);
    out
}

/// One shaped glyph: its outline at its pen position (block px, y down).
#[derive(Clone, Debug)]
pub struct Glyph {
    pub contours: Vec<Subpath>,
    /// The pen position: left edge and baseline (block px).
    pub x: f64,
    pub baseline: f64,
    /// The advance, letter spacing included.
    pub w: f64,
    /// sRGB colour of its run.
    pub color: [f32; 3],
    pub space: bool,
}

/// A decoration bar in block px.
#[derive(Clone, Copy, Debug)]
pub struct Bar {
    pub x0: f64,
    pub x1: f64,
    pub y0: f64,
    pub y1: f64,
    pub color: [f32; 3],
}

/// A text object shaped: its glyphs, decorations and block size.
pub struct Shaped {
    pub glyphs: Vec<Glyph>,
    pub bars: Vec<Bar>,
    pub block_w: f64,
    pub block_h: f64,
    pub asc: f64,
    pub desc: f64,
}

fn srgb(c: &str) -> [f32; 3] {
    let c = hex(c);
    [c.r, c.g, c.b]
}

/// Shape `s` (one line when it runs on a path: line breaks read as spaces).
pub fn shape(s: &TextSpec) -> Option<Shaped> {
    let on_path = s.on_path.is_some();
    let mut runs: Vec<TextRun> = match &s.runs {
        Some(r) if !r.is_empty() => r.clone(),
        _ => vec![TextRun { text: s.text.clone(), ..Default::default() }],
    };
    if on_path {
        for r in &mut runs {
            r.text = r.text.replace(['\n', '\r'], " ");
        }
    }
    if runs.iter().all(|r| r.text.is_empty()) {
        return None;
    }
    let size = s.font_size_px.max(1.0);
    let mut guard = fonts().lock().ok()?;
    let Fonts { system, cache, aliases } = &mut *guard;
    let buffer = make_buffer(system, aliases, s, &runs, on_path);
    let rich = s.runs.as_ref().is_some_and(|r| !r.is_empty());
    let mut out = Shaped { glyphs: Vec::new(), bars: Vec::new(), block_w: 0.0, block_h: 0.0, asc: size * 0.8, desc: size * 0.2 };
    let mut frags: Vec<(f64, f64, f64, usize)> = Vec::new();
    let mut lines = Vec::new();
    for run in buffer.layout_runs() {
        out.block_w = out.block_w.max(f64::from(run.line_w));
        out.block_h = out.block_h.max(f64::from(run.line_top + run.line_height));
        let x0 = run.glyphs.first().map_or(0.0, |g| f64::from(g.x));
        lines.push((f64::from(run.line_top), f64::from(run.line_height), x0, f64::from(run.line_w)));
        for g in run.glyphs {
            let pen = (f64::from(g.x + g.font_size * g.x_offset), f64::from(run.line_y + g.y - g.font_size * g.y_offset));
            let phys = g.physical((0.0, 0.0), 1.0);
            let cmds = cache.get_outline_commands(system, phys.cache_key).map(<[Command]>::to_vec).unwrap_or_default();
            let contours = commands_to_subpaths(&cmds, &|x, y| [x, -y]);
            let text = run.text.get(g.start..g.end).unwrap_or("");
            let r = runs.get(g.metadata);
            let color = srgb(r.and_then(|r| r.color.as_deref()).unwrap_or(&s.color));
            out.glyphs.push(Glyph {
                contours,
                x: pen.0,
                baseline: pen.1,
                w: f64::from(g.w),
                color,
                space: text.chars().all(char::is_whitespace),
            });
            let (gx, gw, base) = (f64::from(g.x), f64::from(g.w), f64::from(run.line_y));
            match frags.last_mut() {
                Some(f) if f.3 == g.metadata && f.2 == base && (gx - f.1).abs() < 0.5 => f.1 = gx + gw,
                _ => frags.push((gx, gx + gw, base, g.metadata)),
            }
        }
    }
    if let Some(bw) = s.box_width.filter(|w| *w > 0.0 && !on_path) {
        out.block_w = bw;
    }
    if rich {
        for &(x0, x1, base, i) in &frags {
            let Some(r) = runs.get(i) else { continue };
            let rs = r.font_size_px.unwrap_or(s.font_size_px).max(1.0);
            let th = (rs * 0.06).max(1.0);
            let color = srgb(r.color.as_deref().unwrap_or(&s.color));
            if r.underline == Some(true) {
                let y0 = base + rs * 0.10;
                out.bars.push(Bar { x0, x1, y0, y1: y0 + th, color });
            }
            if r.strikethrough == Some(true) {
                let y0 = base - rs * 0.28;
                out.bars.push(Bar { x0, x1, y0, y1: y0 + th, color });
            }
        }
    } else if s.underline.unwrap_or(false) {
        let color = srgb(&s.color);
        for &(top, lh, x0, lw) in &lines {
            let y0 = top + (lh - size) / 2.0 + size * 0.92;
            out.bars.push(Bar { x0, x1: x0 + lw, y0, y1: y0 + (size * 0.06).max(1.0), color });
        }
    }
    Some(out)
}

/// A glyph placed: its contours mapped into the text's local px frame.
fn placed_contours(s: &TextSpec, sh: &Shaped) -> Vec<(usize, Vec<Subpath>)> {
    let map_all = |cs: &[Subpath], f: &dyn Fn(Pt) -> Pt| -> Vec<Subpath> {
        cs.iter()
            .map(|sp| Subpath {
                closed: sp.closed,
                anchors: sp
                    .anchors
                    .iter()
                    .map(|a| {
                        let p = f([a.x, a.y]);
                        let mut o = PathAnchor { x: p[0], y: p[1], kind: a.kind, ..Default::default() };
                        if a.has_in() {
                            let q = f([a.x + a.in_handle()[0], a.y + a.in_handle()[1]]);
                            (o.in_x, o.in_y) = (Some(q[0] - p[0]), Some(q[1] - p[1]));
                        }
                        if a.has_out() {
                            let q = f([a.x + a.out_handle()[0], a.y + a.out_handle()[1]]);
                            (o.out_x, o.out_y) = (Some(q[0] - p[0]), Some(q[1] - p[1]));
                        }
                        o
                    })
                    .collect(),
            })
            .collect()
    };
    match &s.on_path {
        None => sh.glyphs.iter().enumerate().map(|(i, g)| (i, map_all(&g.contours, &|p| [p[0] + g.x, p[1] + g.baseline]))).collect(),
        Some(tp) => {
            let size = s.font_size_px.max(1.0);
            let pl = path_polyline(tp, size);
            let widths: Vec<f64> = sh.glyphs.iter().map(|g| g.w).collect();
            let mut placed = place_glyphs(&pl, tp, &widths, path_align(s.align));
            align_to_path(&mut placed, tp.valign.unwrap_or(VAlign::Baseline), sh.asc, sh.desc);
            placed
                .iter()
                .filter(|p| !sh.glyphs[p.index].space)
                .map(|p| {
                    let g = &sh.glyphs[p.index];
                    let dx = -(g.w - s.letter_spacing) / 2.0;
                    let (c, sn) = (p.angle.cos(), p.angle.sin());
                    (
                        p.index,
                        map_all(&g.contours, &|q| {
                            let (x, y) = (q[0] + dx, q[1]);
                            [p.x + x * c - y * sn, p.y + x * sn + y * c]
                        }),
                    )
                })
                .collect()
        }
    }
}

pub(crate) fn path_align(a: Align) -> PathAlign {
    match a {
        Align::Left => PathAlign::Left,
        Align::Center => PathAlign::Center,
        Align::Right => PathAlign::Right,
    }
}

/// The text's local frame to the document: rotated about (x, y).
fn to_doc(s: &TextSpec) -> impl Fn(Pt) -> Pt + '_ {
    let (c, sn) = (s.rotation.cos(), s.rotation.sin());
    move |p: Pt| [s.x + p[0] * c - p[1] * sn, s.y + p[0] * sn + p[1] * c]
}

fn map_subpaths(subs: &[Subpath], f: &dyn Fn(Pt) -> Pt) -> Vec<Subpath> {
    let spec = PathSpec { subpaths: subs.to_vec(), ..Default::default() };
    // The text frame is a rotation and a move: handles turn with it.
    let o = f([0.0, 0.0]);
    let ex = f([1.0, 0.0]);
    let ey = f([0.0, 1.0]);
    let m = onepaint_stroke::bezier::Affine { a: ex[0] - o[0], b: ex[1] - o[1], c: ey[0] - o[0], d: ey[1] - o[1], e: o[0], f: o[1] };
    onepaint_stroke::bezier::affine(&spec, &m).subpaths
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Subpath {
    Subpath {
        anchors: vec![PathAnchor::corner(x0, y0), PathAnchor::corner(x1, y0), PathAnchor::corner(x1, y1), PathAnchor::corner(x0, y1)],
        closed: true,
    }
}

fn fill_spec(subpaths: Vec<Subpath>, color: [f32; 3]) -> PathSpec {
    PathSpec {
        subpaths,
        fill: Some(PathFill { color, opacity: 1.0, ..Default::default() }),
        fill_rule: Some(FillRule::Nonzero),
        ..Default::default()
    }
}

/// The text object as vector shapes in document px, bottom first: the
/// background, the outline stroke (every glyph in one shape), one filled
/// shape per glyph, then the underline and strikethrough bars. Balloon
/// text has none.
pub fn outline_specs(s: &TextSpec) -> Vec<PathSpec> {
    if s.balloon.is_some() {
        return Vec::new();
    }
    let Some(sh) = shape(s) else { return Vec::new() };
    let doc = to_doc(s);
    let glyphs = placed_contours(s, &sh);
    let mut out = Vec::new();
    if s.on_path.is_none()
        && let Some(bg) = s.bg_color.as_deref()
    {
        let bp = spec_font_size(s) * 0.18;
        out.push(fill_spec(map_subpaths(&[rect(-bp, -bp, sh.block_w + bp, sh.block_h + bp)], &doc), srgb(bg)));
    }
    let ow = s.outline_width.unwrap_or(0.0);
    if ow > 0.0 {
        let all: Vec<Subpath> = glyphs.iter().flat_map(|(_, c)| c.iter().cloned()).collect();
        if !all.is_empty() {
            out.push(PathSpec {
                subpaths: map_subpaths(&all, &doc),
                stroke: Some(PathStroke {
                    kind: Some(StrokeKind::Plain),
                    brush_id: "plain".into(),
                    size: ow * 2.0,
                    color: srgb(s.outline_color.as_deref().unwrap_or("#000000")),
                    opacity: 1.0,
                    cap: Some(LineCap::Round),
                    join: Some(LineJoin::Round),
                    miter_limit: Some(2.0),
                    ..Default::default()
                }),
                ..Default::default()
            });
        }
    }
    for (i, c) in &glyphs {
        if !c.is_empty() {
            out.push(fill_spec(map_subpaths(c, &doc), sh.glyphs[*i].color));
        }
    }
    if s.on_path.is_none() {
        // One shape per bar colour.
        let mut by: Vec<([f32; 3], Vec<Subpath>)> = Vec::new();
        for b in &sh.bars {
            let r = rect(b.x0, b.y0, b.x1, b.y1);
            match by.iter_mut().find(|(c, _)| *c == b.color) {
                Some((_, v)) => v.push(r),
                None => by.push((b.color, vec![r])),
            }
        }
        for (c, rs) in by {
            out.push(fill_spec(map_subpaths(&rs, &doc), c));
        }
    }
    out
}

/// A path text's doc-space box: the placed glyph boxes (or the path when
/// nothing fits), corners TL, TR, BR, BL in the text's frame.
pub fn path_quad(s: &TextSpec) -> Option<[Pt; 4]> {
    let tp = s.on_path.as_ref()?;
    let size = s.font_size_px.max(1.0);
    let pl = path_polyline(tp, size);
    let sh = shape(s);
    let widths: Vec<f64> = sh.as_ref().map(|sh| sh.glyphs.iter().map(|g| g.w).collect()).unwrap_or_default();
    let mut placed = place_glyphs(&pl, tp, &widths, path_align(s.align));
    if let Some(sh) = &sh {
        align_to_path(&mut placed, tp.valign.unwrap_or(VAlign::Baseline), sh.asc, sh.desc);
    }
    let (lo, hi) = placed_bounds(&placed, &widths, size).or_else(|| {
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in &pl.pts {
            lo = [lo[0].min(p[0]), lo[1].min(p[1])];
            hi = [hi[0].max(p[0]), hi[1].max(p[1])];
        }
        (lo[0] <= hi[0]).then_some((lo, hi))
    })?;
    let doc = to_doc(s);
    Some([doc(lo), doc([hi[0], lo[1]]), doc(hi), doc([lo[0], hi[1]])])
}

/// A path text's start marker and end bracket, in document px
/// (happypaint `paint-canvas.tsx` path handles). On a closed path with no
/// end they meet.
pub fn path_handles(s: &TextSpec) -> Option<(Pt, Pt)> {
    let tp = s.on_path.as_ref()?;
    let pl = path_polyline(tp, s.font_size_px.max(1.0));
    let total = pl.length();
    if total <= 0.0 {
        return None;
    }
    let s0 = tp.start.unwrap_or(0.0).clamp(0.0, 1.0) * total;
    let end = span_end(tp, total, s0);
    let doc = to_doc(s);
    let e = if pl.closed { end.rem_euclid(total) } else { end };
    Some((doc(point_at_length(&pl, s0)), doc(point_at_length(&pl, e))))
}

/// How far along the path (0..1) the point nearest document point `d` is.
pub fn path_fraction_at(s: &TextSpec, d: Pt) -> Option<f64> {
    let tp = s.on_path.as_ref()?;
    let pl = path_polyline(tp, s.font_size_px.max(1.0));
    let total = pl.length();
    if total <= 0.0 {
        return None;
    }
    let (c, sn) = (s.rotation.cos(), s.rotation.sin());
    let (dx, dy) = (d[0] - s.x, d[1] - s.y);
    let local = [dx * c + dy * sn, -dx * sn + dy * c];
    Some((nearest_length(&pl, local) / total).clamp(0.0, 1.0))
}

/// A handle dragged to `d`: the start (clamped to 0..1), or the end (on an
/// open path at least the start; at the very end, no end).
pub fn drag_path_handle(s: &mut TextSpec, end: bool, d: Pt) {
    let Some(f) = path_fraction_at(s, d) else { return };
    let Some(tp) = s.on_path.as_mut() else { return };
    if end {
        let f = if tp.path.closed { f } else { f.max(tp.start.unwrap_or(0.0)) };
        tp.end = (f < 0.999).then_some(f);
    } else {
        tp.start = Some(f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cosmic_text::Command as C;

    fn v(x: f32, y: f32) -> C {
        C::MoveTo([x, y].into())
    }

    fn id(x: f64, y: f64) -> Pt {
        [x, y]
    }

    #[test]
    fn a_square_contour_closes_onto_its_start_all_corners() {
        let cmds = [
            v(0.0, 0.0),
            C::LineTo([10.0, 0.0].into()),
            C::LineTo([10.0, 10.0].into()),
            C::LineTo([0.0, 10.0].into()),
            C::LineTo([0.0, 0.0].into()),
            C::Close,
        ];
        let s = commands_to_subpaths(&cmds, &id);
        assert_eq!(s.len(), 1);
        assert!(s[0].closed);
        assert_eq!(s[0].anchors.len(), 4);
        assert!(s[0].anchors.iter().all(|a| a.kind == AnchorKind::Corner && !a.has_in() && !a.has_out()));
    }

    #[test]
    fn a_quadratic_is_raised_to_the_identical_cubic_and_the_map_applies() {
        let cmds = [v(0.0, 0.0), C::QuadTo([30.0, 30.0].into(), [60.0, 0.0].into()), C::Close];
        let s = commands_to_subpaths(&cmds, &id);
        let a = &s[0].anchors;
        assert!((a[0].out_x.unwrap() - 20.0).abs() < 1e-9 && (a[0].out_y.unwrap() - 20.0).abs() < 1e-9);
        assert!((a[1].in_x.unwrap() + 20.0).abs() < 1e-9);
        // Flip and scale; two contours stay apart.
        let two = [
            v(0.0, 0.0),
            C::LineTo([1.0, 0.0].into()),
            C::LineTo([1.0, 1.0].into()),
            C::Close,
            v(5.0, 5.0),
            C::LineTo([6.0, 5.0].into()),
            C::LineTo([6.0, 6.0].into()),
            C::Close,
        ];
        let s = commands_to_subpaths(&two, &|x, y| [x * 2.0, -y * 2.0]);
        assert_eq!(s.len(), 2);
        assert_eq!((s[1].anchors[2].x, s[1].anchors[2].y), (12.0, -12.0));
    }

    #[test]
    fn a_curve_ending_on_the_start_hands_its_in_handle_to_the_first_anchor() {
        let cmds =
            [v(0.0, 0.0), C::LineTo([10.0, 0.0].into()), C::CurveTo([10.0, 5.0].into(), [5.0, 10.0].into(), [0.0, 0.0].into()), C::Close];
        let s = commands_to_subpaths(&cmds, &id);
        let a = &s[0].anchors;
        assert_eq!(a.len(), 2);
        assert_eq!((a[0].in_x, a[0].in_y), (Some(5.0), Some(10.0)));
    }

    #[test]
    fn path_handles_drag_along_the_path() {
        use crate::on_path::TextPath;
        // A 200 px line from (100, 50), in em at 40 px.
        let mut s = spec("Hi");
        s.on_path = Some(TextPath {
            path: Subpath { anchors: vec![PathAnchor::corner(0.0, 0.0), PathAnchor::corner(5.0, 0.0)], closed: false },
            start: Some(0.25),
            end: None,
            flip: false,
            valign: None,
            source: None,
            extra: Default::default(),
        });
        let (a, b) = path_handles(&s).unwrap();
        assert!((a[0] - 150.0).abs() < 1e-6 && (a[1] - 50.0).abs() < 1e-6, "{a:?}");
        assert!((b[0] - 300.0).abs() < 1e-6, "{b:?}");
        drag_path_handle(&mut s, true, [200.0, 60.0]);
        assert!((s.on_path.as_ref().unwrap().end.unwrap() - 0.5).abs() < 1e-6);
        // The end can't pass the start on an open path; at the end it is none.
        drag_path_handle(&mut s, true, [110.0, 50.0]);
        assert_eq!(s.on_path.as_ref().unwrap().end, Some(0.25));
        drag_path_handle(&mut s, true, [400.0, 50.0]);
        assert_eq!(s.on_path.as_ref().unwrap().end, None);
        drag_path_handle(&mut s, false, [0.0, 0.0]);
        assert_eq!(s.on_path.as_ref().unwrap().start, Some(0.0));
    }

    fn spec(text: &str) -> TextSpec {
        TextSpec { text: text.into(), font_size_px: 40.0, x: 100.0, y: 50.0, color: "#ff0000".into(), ..Default::default() }
    }

    #[test]
    fn text_becomes_one_filled_shape_per_glyph() {
        let s = spec("Hi");
        let specs = outline_specs(&s);
        assert_eq!(specs.len(), 2, "one per glyph");
        assert!(specs.iter().all(|p| p.fill.as_ref().unwrap().color == [1.0, 0.0, 0.0] && p.fill_rule == Some(FillRule::Nonzero)));
        let b =
            specs[0].subpaths.iter().flat_map(|s| &s.anchors).fold([f64::INFINITY, f64::INFINITY], |m, a| [m[0].min(a.x), m[1].min(a.y)]);
        assert!(b[0] >= 99.0 && b[1] >= 50.0, "glyphs sit in the block below and right of x, y: {b:?}");
        // The outline is one stroked shape under the glyphs; a background goes under that.
        let s2 = TextSpec { outline_width: Some(3.0), bg_color: Some("#00ff00".into()), ..s.clone() };
        let specs = outline_specs(&s2);
        assert_eq!(specs.len(), 4);
        assert_eq!(specs[0].fill.as_ref().unwrap().color, [0.0, 1.0, 0.0]);
        assert_eq!(specs[1].stroke.as_ref().unwrap().size, 6.0);
        assert!(
            outline_specs(&TextSpec { text: "  ".into(), ..s.clone() }).is_empty()
                || outline_specs(&TextSpec { text: "  ".into(), ..s }).iter().all(|p| p.subpaths.is_empty())
        );
    }

    #[test]
    fn path_text_follows_its_path() {
        use crate::on_path::TextPath;
        let s = TextSpec {
            on_path: Some(TextPath {
                // A line 10 em long going down, from the text's origin.
                path: Subpath { anchors: vec![PathAnchor::corner(0.0, 0.0), PathAnchor::corner(0.0, 10.0)], closed: false },
                start: None,
                end: None,
                flip: false,
                valign: None,
                source: None,
                extra: Default::default(),
            }),
            ..spec("II")
        };
        let specs = outline_specs(&s);
        assert_eq!(specs.len(), 2);
        // Turned a quarter: the glyphs run down x = 100, their tops pointing
        // right (as text turned 90° clockwise), the baseline on the path.
        for p in &specs {
            for a in p.subpaths.iter().flat_map(|s| &s.anchors) {
                assert!(a.x >= 99.5 && a.x <= 140.0 && a.y >= 50.0, "{a:?}");
            }
        }
        let q = path_quad(&s).unwrap();
        assert!(q.iter().all(|p| p[1] >= 49.0));
    }
}
