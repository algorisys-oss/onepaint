//! Exact ("plain") drawing of vector shapes (happypaint
//! `engine/vector/vector-paths.ts`, `drawVectorSpecs`). happypaint draws
//! these with the browser's Canvas 2D in 8-bit sRGB; tiny-skia follows the
//! same model, so a shape here looks as it does there: each fill (by the
//! shape's rule, absent = even-odd) under its own plain stroke, with Canvas
//! caps, joins, miter limit and dashes, gradients under their transform,
//! clip groups and hidden shapes. Brush strokes are not drawn here: the
//! brush engine draws those.
//!
//! Drawing goes tile by tile (256 px, the document's tiles) in parallel,
//! culled by each shape's bounds, so a redraw of a damaged rectangle is
//! bit-identical to the same part of a full one.

use crate::connector_jumps::jumped;
use crate::tree::{ClipLookup, VectorNode};
use onepaint_stroke::appearance::{any_art, has_appearance, paints_of, splits};
use onepaint_stroke::arrowheads::{HeadRole, PaintGroup, paint_groups};
use onepaint_stroke::bezier::{
    FillRule, Gradient, GradientKind, LineCap, LineJoin, PathSpec, PathStroke, ShapeBlend, Spread, Subpath, cubic_at, segment_controls,
};
use onepaint_stroke::corners::{bake_corners, has_live_corners};
use onepaint_stroke::effects::{reshapes, shadow_of};
use rayon::prelude::*;
use std::borrow::Cow;
use tiny_skia as sk;

pub const DEFAULT_MITER_LIMIT: f64 = 4.0;

/// An exact vector stroke (not the textured brush).
pub fn is_plain(s: Option<&PathStroke>) -> bool {
    s.is_some_and(PathStroke::is_plain)
}

/// A shape that draws entirely as vector: its stroke, if any, is plain.
pub fn is_vector_spec(spec: &PathSpec) -> bool {
    spec.stroke.as_ref().is_none_or(PathStroke::is_plain)
}

/// How far a plain stroke's paint reaches past the geometry: half the
/// width, times the miter limit at sharp corners, times √2 for square caps.
pub fn plain_stroke_pad(s: &PathStroke) -> f64 {
    let half = s.size.max(0.0) / 2.0;
    let miter = if s.join == Some(LineJoin::Miter) { s.miter_limit.unwrap_or(DEFAULT_MITER_LIMIT).max(1.0) } else { 1.0 };
    let cap = if s.cap == Some(LineCap::Square) { std::f64::consts::SQRT_2 } else { 1.0 };
    half * miter.max(cap)
}

/// A shape's paint bounds `[x, y, w, h]` in document px, or `None` with no
/// anchors: the box of anchors and control points (it holds every cubic),
/// padded by the stroke's reach and 1 px of anti-aliasing.
/// With an appearance stack, the box of every part (the widest stroke); with
/// a drop shadow, the shadow's box too (offset plus 1.5·blur + 1). A brush
/// counts as drawn (a scatter reaches past the line), with its line.
pub fn spec_bounds(spec: &PathSpec) -> Option<[f64; 4]> {
    if splits(spec) { bounds_with(spec, &paints_of(spec)) } else { bounds_with(spec, std::slice::from_ref(spec)) }
}

/// [`spec_bounds`] with the shape's paint parts already made.
fn bounds_with(spec: &PathSpec, parts: &[PathSpec]) -> Option<[f64; 4]> {
    let line = any_art(spec).then(|| part_bounds(&PathSpec { stroke: None, ..spec.clone() })).flatten();
    let own = parts.iter().filter_map(part_bounds).chain(line).reduce(union_box)?;
    Some(match shadow_of(spec) {
        Some(sh) => {
            let r = crate::shadow::shadow_reach(&sh);
            union_box(own, [own[0] + sh.dx - r, own[1] + sh.dy - r, own[2] + 2.0 * r, own[3] + 2.0 * r])
        }
        None => own,
    })
}

fn union_box(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    let (x0, y0) = (a[0].min(b[0]), a[1].min(b[1]));
    let (x1, y1) = ((a[0] + a[2]).max(b[0] + b[2]), (a[1] + a[3]).max(b[1] + b[3]));
    [x0, y0, x1 - x0, y1 - y0]
}

fn part_bounds(spec: &PathSpec) -> Option<[f64; 4]> {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut add = |x: f64, y: f64| {
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
    };
    for sub in onepaint_stroke::corners::geometry_of(spec).iter() {
        for a in &sub.anchors {
            add(a.x, a.y);
            if a.has_in() {
                add(a.x + a.in_handle()[0], a.y + a.in_handle()[1]);
            }
            if a.has_out() {
                add(a.x + a.out_handle()[0], a.y + a.out_handle()[1]);
            }
        }
    }
    if x1 < x0 {
        return None;
    }
    // A brush stroke reaches half its size; a plain one maybe further.
    // A width profile reaches its widest point (v0.248.0).
    let pad =
        spec.stroke.as_ref().map_or(0.0, |s| {
            if s.is_plain() { plain_stroke_pad(s) * crate::widths::max_width_mul(Some(s)) } else { s.size.max(0.0) / 2.0 }
        }) + 1.0;
    Some([x0 - pad, y0 - pad, x1 - x0 + 2.0 * pad, y1 - y0 + 2.0 * pad])
}

/// How far a flattened curve may stray from the true one, in px.
pub const FLATNESS: f64 = 0.05;

/// Line segments for a cubic within [`FLATNESS`] px (Wang's formula).
fn cubic_steps(c: &[[f64; 2]; 4]) -> usize {
    let dd = |a: [f64; 2], b: [f64; 2], d: [f64; 2]| (a[0] - 2.0 * b[0] + d[0]).hypot(a[1] - 2.0 * b[1] + d[1]);
    let m = dd(c[0], c[1], c[2]).max(dd(c[1], c[2], c[3]));
    let n = (0.75 * m / FLATNESS).sqrt().ceil();
    if n.is_finite() { (n as usize).clamp(1, 1024) } else { 1 }
}

/// Subpaths as a tiny-skia path: a segment without handles is a line,
/// otherwise a cubic; a closed subpath draws its closing segment, then
/// closes, so its first corner is a real join (`traceSubpaths`).
fn trace<'a>(subs: impl Iterator<Item = &'a Subpath>) -> Option<sk::Path> {
    let mut pb = sk::PathBuilder::new();
    for sub in subs {
        let a = &sub.anchors;
        let Some(first) = a.first() else { continue };
        pb.move_to(first.x as f32, first.y as f32);
        let n = if sub.closed { a.len() } else { a.len() - 1 };
        for i in 0..n {
            let (from, to) = (&a[i], &a[(i + 1) % a.len()]);
            if !from.has_out() && !to.has_in() {
                pb.line_to(to.x as f32, to.y as f32);
            } else {
                // Flattened here, not by tiny-skia: its cubic edges are
                // chopped at the pixmap's bounds, so one tile and a whole
                // render would disagree along a curve.
                let c = segment_controls(from, to);
                let n = cubic_steps(&c);
                for k in 1..=n {
                    let q = cubic_at(&c, k as f64 / n as f64);
                    pb.line_to(q[0] as f32, q[1] as f32);
                }
            }
        }
        if sub.closed {
            pb.close();
        }
    }
    pb.finish()
}

/// The closed subpaths a fill (or a clip) uses.
fn fill_path(spec: &PathSpec) -> Option<sk::Path> {
    trace(onepaint_stroke::corners::geometry_of(spec).iter().filter(|s| s.closed && s.anchors.len() >= 3))
}

fn rule(r: FillRule) -> sk::FillRule {
    match r {
        FillRule::Nonzero => sk::FillRule::Winding,
        FillRule::Evenodd => sk::FillRule::EvenOdd,
    }
}

fn colour(c: [f32; 3], a: f32) -> sk::Color {
    let c = c.map(|v| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 });
    sk::Color::from_rgba(c[0], c[1], c[2], if a.is_finite() { a.clamp(0.0, 1.0) } else { 0.0 }).unwrap_or(sk::Color::BLACK)
}

/// The shader for a gradient fill, in document space (the draw transform is
/// applied on top). `None` when it is squashed flat: the first stop shows.
fn gradient_shader(g: &Gradient, opacity: f32) -> Option<sk::Shader<'static>> {
    let m = &g.transform;
    crate::gradient::invert(m)?;
    let stops: Vec<sk::GradientStop> = crate::gradient::linear_stops(&g.stops)
        .iter()
        .map(|s| sk::GradientStop::new(s.offset.clamp(0.0, 1.0) as f32, colour(s.color, s.opacity * opacity)))
        .collect();
    let mode = match g.spread.unwrap_or_default() {
        Spread::Pad => sk::SpreadMode::Pad,
        Spread::Reflect => sk::SpreadMode::Reflect,
        Spread::Repeat => sk::SpreadMode::Repeat,
    };
    let ts = sk::Transform::from_row(m.a as f32, m.b as f32, m.c as f32, m.d as f32, m.e as f32, m.f as f32);
    match g.kind {
        GradientKind::Linear => sk::LinearGradient::new(sk::Point::from_xy(0.0, 0.0), sk::Point::from_xy(1.0, 0.0), stops, mode, ts),
        GradientKind::Radial => {
            // SVG's radial family from the focal point (kept just inside
            // the circle) out to the unit circle.
            let (mut fx, mut fy) = g.focal.map_or((0.0, 0.0), |f| (f.x, f.y));
            let fl = fx.hypot(fy);
            if fl > 0.999 {
                (fx, fy) = (fx * 0.999 / fl, fy * 0.999 / fl);
            }
            sk::RadialGradient::new(sk::Point::from_xy(fx as f32, fy as f32), sk::Point::from_xy(0.0, 0.0), 1.0, stops, mode, ts)
        }
    }
}

/// A plain stroke's style; a dash list with a negative or non-finite entry,
/// or all zeros, draws solid; an odd list repeats once (`setLineDash`).
fn stroke_style(s: &PathStroke) -> sk::Stroke {
    let dash = s.dash.as_deref().unwrap_or(&[]);
    let valid = !dash.is_empty() && dash.iter().all(|d| d.is_finite() && *d >= 0.0) && dash.iter().any(|d| *d > 0.0);
    let dash = valid
        .then(|| {
            let mut d: Vec<f32> = dash.iter().map(|v| *v as f32).collect();
            if d.len() % 2 == 1 {
                d.extend_from_within(..);
            }
            sk::StrokeDash::new(d, 0.0)
        })
        .flatten();
    sk::Stroke {
        width: s.size.max(0.0) as f32,
        miter_limit: s.miter_limit.unwrap_or(DEFAULT_MITER_LIMIT).max(1.0) as f32,
        line_cap: match s.cap.unwrap_or_default() {
            LineCap::Butt => sk::LineCap::Butt,
            LineCap::Round => sk::LineCap::Round,
            LineCap::Square => sk::LineCap::Square,
        },
        line_join: match s.join.unwrap_or_default() {
            LineJoin::Miter => sk::LineJoin::Miter,
            LineJoin::Round => sk::LineJoin::Round,
            LineJoin::Bevel => sk::LineJoin::Bevel,
        },
        dash,
    }
}

/// The intersection of `clips` (outermost first) as a mask, or `None` when
/// a clip has no area (then nothing shows).
fn clip_mask(clips: &[&PathSpec], w: u32, h: u32, ts: sk::Transform) -> Option<sk::Mask> {
    let mut mask = sk::Mask::new(w, h)?;
    for (i, c) in clips.iter().enumerate() {
        let p = fill_path(c)?;
        if i == 0 {
            mask.fill_path(&p, rule(c.fill_rule()), true, ts);
        } else {
            mask.intersect_path(&p, rule(c.fill_rule()), true, ts);
        }
    }
    Some(mask)
}

/// Draw one shape's fill and plain stroke.
fn draw_spec(pm: &mut sk::PixmapMut, spec: &PathSpec, ts: sk::Transform, mask: Option<&sk::Mask>) {
    if let Some(f) = spec.fill.as_ref().filter(|f| f.opacity > 0.0)
        && let Some(path) = fill_path(spec)
    {
        let mut paint = sk::Paint { anti_alias: true, ..Default::default() };
        match f.gradient.as_ref().and_then(|g| gradient_shader(g, f.opacity)) {
            Some(sh) => paint.shader = sh,
            None => {
                let c = f.gradient.as_ref().map(crate::gradient::first_colour);
                let (rgb, a) = c.map_or((f.color, f.opacity), |c| ([c[0] as f32, c[1] as f32, c[2] as f32], c[3] as f32 * f.opacity));
                paint.set_color(colour(rgb, a));
            }
        }
        pm.fill_path(&path, &paint, rule(spec.fill_rule()), ts, mask);
    }
    if let Some(s) = spec.stroke.as_ref().filter(|s| s.is_plain() && s.size > 0.0 && s.opacity > 0.0)
        && crate::widths::has_widths(Some(s))
    {
        // A width profile: its same-wound pieces filled nonzero are their union.
        let mut pb = sk::PathBuilder::new();
        for ring in crate::widths::width_rings(spec) {
            pb.move_to(ring[0][0] as f32, ring[0][1] as f32);
            for p in &ring[1..] {
                pb.line_to(p[0] as f32, p[1] as f32);
            }
            pb.close();
        }
        if let Some(path) = pb.finish() {
            let mut paint = sk::Paint { anti_alias: true, ..Default::default() };
            paint.set_color(colour(s.color, s.opacity));
            pm.fill_path(&path, &paint, sk::FillRule::Winding, ts, mask);
        }
    } else if let Some(s) = spec.stroke.as_ref().filter(|s| s.is_plain() && s.size > 0.0 && s.opacity > 0.0)
        && let Some(path) = trace(onepaint_stroke::corners::geometry_of(spec).iter())
    {
        let mut paint = sk::Paint { anti_alias: true, ..Default::default() };
        paint.set_color(colour(s.color, s.opacity));
        pm.stroke_path(&path, &paint, &stroke_style(s), ts, mask);
    }
}

/// Is this a piece of a brush's artwork outside the image? A long line has
/// thousands, and a tile shows a few.
fn off_image(p: &PathSpec, ts: sk::Transform, w: u32, h: u32) -> bool {
    if !matches!(p.head, HeadRole::Art { .. }) {
        return false;
    }
    let Some(b) = part_bounds(p) else { return true };
    let rect = sk::Rect::from_xywh(b[0] as f32, b[1] as f32, b[2] as f32, b[3] as f32).and_then(|r| r.transform(ts));
    rect.is_some_and(|r| r.right() < 0.0 || r.bottom() < 0.0 || r.left() > w as f32 || r.top() > h as f32)
}

/// Draw a shape's parts in order; a translucent line and its arrowheads, or
/// a translucent brush's artwork, as one through a scratch image.
fn draw_parts(pm: &mut sk::PixmapMut, parts: &[PathSpec], ts: sk::Transform, mask: Option<&sk::Mask>) {
    let (w, h) = (pm.width(), pm.height());
    for g in paint_groups(parts) {
        match g {
            PaintGroup::Part(p) if off_image(p, ts, w, h) => {}
            PaintGroup::Part(p) => draw_spec(pm, p, ts, mask),
            PaintGroup::Group(group, opacity) => {
                let shown: Vec<&PathSpec> = group.iter().filter(|p| !off_image(p, ts, w, h)).collect();
                if shown.is_empty() {
                    continue;
                }
                let Some(mut scratch) = sk::Pixmap::new(w, h) else { continue };
                for p in shown {
                    draw_spec(&mut scratch.as_mut(), p, ts, None);
                }
                let paint = sk::PixmapPaint { opacity: opacity.clamp(0.0, 1.0), ..Default::default() };
                pm.draw_pixmap(0, 0, scratch.as_ref(), &paint, sk::Transform::identity(), mask);
            }
        }
    }
}

/// Draw `specs` in order into `pm`, whose pixel (0, 0) shows document
/// point `origin`, at `scale` pixels per document px. Shapes outside it
/// are skipped by their bounds. `only` draws just those shapes (by index),
/// still clipped by the others.
pub fn draw(pm: &mut sk::PixmapMut, specs: &[PathSpec], tree: Option<&[VectorNode]>, origin: [f64; 2], scale: f64, only: Option<&[usize]>) {
    let specs = &jumped(specs);
    draw_prepared(pm, specs, &prepare(specs, only), tree, origin, scale, only);
}

/// The paint parts and bounds of a shape drawn with a brush: bending the
/// artwork is too slow to do again for each tile.
type Prepared = Option<(Vec<PathSpec>, Option<[f64; 4]>)>;

fn prepare(specs: &[PathSpec], only: Option<&[usize]>) -> Vec<Prepared> {
    let one = |(i, s): (usize, &PathSpec)| {
        (any_art(s) && !s.hidden && only.is_none_or(|o| o.contains(&i))).then(|| {
            let parts = paints_of(s).into_owned();
            let b = bounds_with(s, &parts);
            (parts, b)
        })
    };
    specs.par_iter().enumerate().map(one).collect()
}

fn draw_prepared(
    pm: &mut sk::PixmapMut,
    specs: &[PathSpec],
    prepared: &[Prepared],
    tree: Option<&[VectorNode]>,
    origin: [f64; 2],
    scale: f64,
    only: Option<&[usize]>,
) {
    let clips = ClipLookup::new(tree, specs);
    let ts = sk::Transform::from_row(scale as f32, 0.0, 0.0, scale as f32, (-origin[0] * scale) as f32, (-origin[1] * scale) as f32);
    let (w, h) = (pm.width(), pm.height());
    let view = [origin[0], origin[1], f64::from(w) / scale, f64::from(h) / scale];
    for (i, spec) in specs.iter().enumerate() {
        if only.is_some_and(|o| !o.contains(&i))
            || clips.skips(spec)
            || !is_vector_spec(spec) && spec.fill.is_none() && !has_appearance(spec)
        {
            continue;
        }
        let made = prepared.get(i).and_then(Option::as_ref);
        let Some(b) = made.map_or_else(|| spec_bounds(spec), |m| m.1) else { continue };
        if b[0] > view[0] + view[2] || b[1] > view[1] + view[3] || b[0] + b[2] < view[0] || b[1] + b[3] < view[1] {
            continue;
        }
        let chain = clips.clips_of(spec);
        let mask = if chain.is_empty() {
            None
        } else {
            let Some(m) = clip_mask(&chain, w, h, ts) else { continue };
            Some(m)
        };
        if !spec.isolates() {
            draw_whole(pm, spec, made.map(|m| &m.0[..]), ts, scale, mask.as_ref());
            continue;
        }
        // Its own opacity or blend mode (v0.260.0): drawn as one image, then
        // put down on the shapes below.
        let opacity = spec.look_opacity() as f32;
        if opacity <= 0.0 {
            continue;
        }
        let Some(mut scratch) = sk::Pixmap::new(w, h) else { continue };
        draw_whole(&mut scratch.as_mut(), &spec.without_look(), made.map(|m| &m.0[..]), ts, scale, None);
        let paint = sk::PixmapPaint { opacity, blend_mode: blend_mode(spec.blend.unwrap_or_default()), ..Default::default() };
        pm.draw_pixmap(0, 0, scratch.as_ref(), &paint, sk::Transform::identity(), mask.as_ref());
    }
}

/// Everything one shape paints, inside `mask`; `made` is its paint parts,
/// when they are made already.
fn draw_whole(pm: &mut sk::PixmapMut, spec: &PathSpec, made: Option<&[PathSpec]>, ts: sk::Transform, scale: f64, mask: Option<&sk::Mask>) {
    let parts = made.map_or_else(|| paints_of(spec), Cow::Borrowed);
    // A drop shadow under every paint at once (v0.251.0).
    if let Some(sh) = shadow_of(spec) {
        crate::shadow::draw_shadow(pm, &sh, ts, scale, mask, &parts, |p, parts, t| {
            draw_parts(p, parts, t, None);
        });
    }
    // Each paint of an appearance stack, bottom first (v0.250.0).
    draw_parts(pm, &parts, ts, mask);
}

fn blend_mode(b: ShapeBlend) -> sk::BlendMode {
    match b {
        ShapeBlend::Normal => sk::BlendMode::SourceOver,
        ShapeBlend::Multiply => sk::BlendMode::Multiply,
        ShapeBlend::Screen => sk::BlendMode::Screen,
        ShapeBlend::Overlay => sk::BlendMode::Overlay,
        ShapeBlend::Darken => sk::BlendMode::Darken,
        ShapeBlend::Lighten => sk::BlendMode::Lighten,
        ShapeBlend::ColorDodge => sk::BlendMode::ColorDodge,
        ShapeBlend::ColorBurn => sk::BlendMode::ColorBurn,
        ShapeBlend::HardLight => sk::BlendMode::HardLight,
        ShapeBlend::SoftLight => sk::BlendMode::SoftLight,
        ShapeBlend::Difference => sk::BlendMode::Difference,
        ShapeBlend::Exclusion => sk::BlendMode::Exclusion,
        ShapeBlend::Hue => sk::BlendMode::Hue,
        ShapeBlend::Saturation => sk::BlendMode::Saturation,
        ShapeBlend::Color => sk::BlendMode::Color,
        ShapeBlend::Luminosity => sk::BlendMode::Luminosity,
    }
}

/// One drawn tile: its key and `TILE`² straight-alpha sRGB RGBA8 pixels.
pub type TileRgba = ((i32, i32), Vec<u8>);

/// The tiles (`tile` px square, keyed by tile column and row) that
/// `specs` paint, at document scale, over the tile-aligned cover of `rect`
/// (`[x, y, w, h]` doc px). Empty tiles are left out. Parallel.
pub fn render_tiles(specs: &[PathSpec], tree: Option<&[VectorNode]>, rect: [i32; 4], tile: i32, only: Option<&[usize]>) -> Vec<TileRgba> {
    if rect[2] <= 0 || rect[3] <= 0 || tile <= 0 {
        return Vec::new();
    }
    let specs = &jumped(specs);
    // Live corners, Roughen and Distort made real once for the whole render, not once
    // per tile and per reader (happypaint caches the outline per shape).
    let baked: Vec<PathSpec>;
    let specs: &[PathSpec] = if specs.iter().any(|s| has_live_corners(s) || reshapes(s)) {
        baked = specs.iter().map(|s| bake_corners(s).into_owned()).collect();
        &baked
    } else {
        specs
    };
    let (tx0, ty0) = (rect[0].div_euclid(tile), rect[1].div_euclid(tile));
    let (tx1, ty1) = ((rect[0] + rect[2] - 1).div_euclid(tile), (rect[1] + rect[3] - 1).div_euclid(tile));
    // Only tiles some shape's bounds reach.
    let prepared = prepare(specs, only);
    let bounds = |i: usize| prepared[i].as_ref().map_or_else(|| spec_bounds(&specs[i]), |m| m.1);
    let boxes: Vec<[f64; 4]> = (0..specs.len()).filter(|i| only.is_none_or(|o| o.contains(i))).filter_map(bounds).collect();
    let keys: Vec<(i32, i32)> = (ty0..=ty1)
        .flat_map(|ty| (tx0..=tx1).map(move |tx| (tx, ty)))
        .filter(|&(tx, ty)| {
            let (x, y, t) = (f64::from(tx * tile), f64::from(ty * tile), f64::from(tile));
            boxes.iter().any(|b| b[0] < x + t && b[1] < y + t && b[0] + b[2] > x && b[1] + b[3] > y)
        })
        .collect();
    keys.into_par_iter()
        .filter_map(|(tx, ty)| {
            // Drawn with a margin and cropped: anti-aliasing at a pixmap's
            // edge differs from the same pixels inside a bigger one.
            const M: u32 = 4;
            let side = tile as u32;
            let mut pm = sk::Pixmap::new(side + 2 * M, side + 2 * M)?;
            let origin = [f64::from(tx * tile) - f64::from(M), f64::from(ty * tile) - f64::from(M)];
            draw_prepared(&mut pm.as_mut(), specs, &prepared, tree, origin, 1.0, only);
            let px = pm.pixels();
            let stride = (side + 2 * M) as usize;
            let mut rgba = Vec::with_capacity((side * side * 4) as usize);
            let mut any = false;
            for y in 0..side as usize {
                let row = (y + M as usize) * stride + M as usize;
                for p in &px[row..row + side as usize] {
                    any |= p.alpha() != 0;
                    let c = p.demultiply();
                    rgba.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
                }
            }
            if !any {
                return None;
            }
            Some(((tx, ty), rgba))
        })
        .collect()
}

/// How much of each tile the clip chain of shape `index` lets through (one
/// byte per pixel, `tile`² long), for paint drawn by something other than
/// this renderer (brush strokes). `None` when the shape is not clipped; a
/// tile left out of the map is fully clipped away.
pub fn clip_coverage(
    specs: &[PathSpec],
    tree: Option<&[VectorNode]>,
    index: usize,
    keys: &[(i32, i32)],
    tile: i32,
) -> Option<std::collections::HashMap<(i32, i32), Vec<u8>>> {
    let clips = ClipLookup::new(tree, specs);
    let chain = clips.clips_of(specs.get(index)?);
    if chain.is_empty() {
        return None;
    }
    const M: u32 = 4;
    let side = tile.max(1) as u32;
    let out = keys
        .par_iter()
        .filter_map(|&(tx, ty)| {
            let ts = sk::Transform::from_translate((-(tx * tile) + M as i32) as f32, (-(ty * tile) + M as i32) as f32);
            let mask = clip_mask(&chain, side + 2 * M, side + 2 * M, ts)?;
            let stride = (side + 2 * M) as usize;
            let data = mask.data();
            let mut cov = Vec::with_capacity((side * side) as usize);
            for y in 0..side as usize {
                let row = (y + M as usize) * stride + M as usize;
                cov.extend_from_slice(&data[row..row + side as usize]);
            }
            cov.iter().any(|c| *c > 0).then_some(((tx, ty), cov))
        })
        .collect();
    Some(out)
}
