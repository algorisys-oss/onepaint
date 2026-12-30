//! How new shapes are styled and how the style bar restyles selected ones
//! (happypaint `state/vector-style-store.ts`). Pure: the app keeps the
//! [`VectorStyle`] in its settings.

use onepaint_stroke::arrowheads::{ArrowHead, ArrowHeadKind, HEAD_OFFSET_MAX, HEAD_SCALE_MAX, HEAD_SCALE_MIN};
use onepaint_stroke::art_brush::{StrokeArt, art_of};
use onepaint_stroke::bezier::{LineCap, LineJoin, PathFill, PathSpec, PathStroke, StrokeKind};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub const WIDTH_MIN: f64 = 0.5;
pub const WIDTH_MAX: f64 = 500.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StrokeStyle {
    /// The textured brush nib.
    #[default]
    Brush,
    /// An exact vector stroke.
    Plain,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DashPreset {
    #[default]
    Solid,
    Dash,
    Dot,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FillFrom {
    /// The foreground swatch.
    #[default]
    Fg,
    /// The background swatch: stroke in the foreground, fill in the back.
    Bg,
}

/// One end's arrowhead as the bar holds it. Its size, offset and flip stay
/// while there is no head, for the next one.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HeadStyle {
    pub kind: Option<ArrowHeadKind>,
    /// Percent of the default size.
    pub scale: f64,
    /// Px along the line, + out past its end.
    pub offset: f64,
    pub flip: bool,
}

impl Default for HeadStyle {
    fn default() -> Self {
        Self { kind: None, scale: 100.0, offset: 0.0, flip: false }
    }
}

pub const HEAD_PCT_MIN: f64 = HEAD_SCALE_MIN * 100.0;
pub const HEAD_PCT_MAX: f64 = HEAD_SCALE_MAX * 100.0;

impl HeadStyle {
    fn sane(mut self) -> Self {
        self.scale = if self.scale.is_finite() { self.scale.clamp(HEAD_PCT_MIN, HEAD_PCT_MAX) } else { 100.0 };
        self.offset = if self.offset.is_finite() { self.offset.clamp(-HEAD_OFFSET_MAX, HEAD_OFFSET_MAX) } else { 0.0 };
        self
    }

    /// The stroke's field; defaults are left out.
    pub fn head(self) -> Option<ArrowHead> {
        let s = self.sane();
        s.kind.map(|kind| ArrowHead {
            kind,
            scale: (s.scale != 100.0).then_some(s.scale / 100.0),
            offset: (s.offset != 0.0).then_some(s.offset),
            flip: (s.flip && kind.flips()).then_some(true),
        })
    }

    fn of(h: Option<&ArrowHead>) -> Self {
        h.map_or_else(Self::default, |h| Self {
            kind: Some(h.kind),
            scale: (h.scale.unwrap_or(1.0) * 100.0).round(),
            offset: h.offset.unwrap_or(0.0),
            flip: h.flip.unwrap_or(false),
        })
    }
}

/// The Pen's and Shape tool's style for new shapes, and what the style bar
/// shows for a selection. Unknown or bad values read back as the default.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VectorStyle {
    pub stroke: StrokeStyle,
    /// Plain stroke width, document px.
    pub width: f64,
    pub cap: LineCap,
    pub join: LineJoin,
    pub dash: DashPreset,
    pub fill_from: FillFrom,
    /// Arrowheads on open plain lines.
    pub start: HeadStyle,
    pub end: HeadStyle,
    /// An art, scatter or pattern brush on plain strokes (happypaint
    /// v0.265.0), by id: a built-in or the drawing's own. `None` = a line.
    pub art: Option<String>,
}

impl Default for VectorStyle {
    fn default() -> Self {
        Self {
            stroke: StrokeStyle::Brush,
            width: 4.0,
            cap: LineCap::Round,
            join: LineJoin::Round,
            dash: DashPreset::Solid,
            fill_from: FillFrom::Fg,
            start: HeadStyle::default(),
            end: HeadStyle::default(),
            art: None,
        }
    }
}

impl VectorStyle {
    /// The style with its width clamped to the allowed range.
    pub fn sane(mut self) -> Self {
        self.width = if self.width.is_finite() { self.width.clamp(WIDTH_MIN, WIDTH_MAX) } else { 4.0 };
        (self.start, self.end) = (self.start.sane(), self.end.sane());
        self.art = self.art.filter(|a| !a.is_empty() && a.len() <= 64);
        self
    }

    /// The size the bar's Head field shows: the end's, or the start's while
    /// there is no end head.
    pub fn head_scale(&self) -> f64 {
        if self.end.kind.is_some() { self.end.scale } else { self.start.scale }
    }
}

/// A dash pattern in proportion to the width (`dashFor`).
pub fn dash_for(preset: DashPreset, width: f64) -> Option<Vec<f64>> {
    let w = width.max(0.5);
    match preset {
        DashPreset::Solid => None,
        DashPreset::Dash => Some(vec![w * 3.0, w * 2.0]),
        DashPreset::Dot => Some(vec![w, w * 1.5]),
    }
}

/// The preset nearest a stored pattern (`dashPresetOf`).
pub fn dash_preset_of(dash: Option<&[f64]>, width: f64) -> DashPreset {
    match dash {
        Some(d) if d.len() >= 2 && d.iter().any(|v| *v > 0.0) => {
            if d[0] >= width.max(0.5) * 2.0 {
                DashPreset::Dash
            } else {
                DashPreset::Dot
            }
        }
        _ => DashPreset::Solid,
    }
}

/// The current brush, as a new shape's stroke uses it.
#[derive(Clone, Debug, Default)]
pub struct BrushRef {
    pub id: String,
    pub size: f64,
    pub opacity: f32,
    pub seed: u32,
    /// A frozen copy of the brush, so the shape keeps its look.
    pub snapshot: Option<serde_json::Value>,
    /// The style's art, scatter or pattern brush, for a plain stroke.
    pub art: Option<Arc<StrokeArt>>,
}

/// The stroke a new shape gets (`strokeForNewPath`): the brush as it is now,
/// or a plain stroke in the style's width, ends, corners and dash.
pub fn stroke_for_new_path(style: &VectorStyle, brush: &BrushRef, color: [f32; 3]) -> PathStroke {
    let base = PathStroke { brush_id: brush.id.clone(), color, opacity: brush.opacity, ..Default::default() };
    match style.stroke {
        StrokeStyle::Brush => PathStroke { size: brush.size, seed: Some(brush.seed), brush: brush.snapshot.clone(), ..base },
        StrokeStyle::Plain => PathStroke {
            kind: Some(StrokeKind::Plain),
            size: style.width,
            cap: Some(style.cap),
            join: Some(style.join),
            dash: dash_for(style.dash, style.width),
            start_head: style.start.head(),
            end_head: style.end.head(),
            // The seed places a scatter brush's copies.
            seed: brush.art.as_ref().map(|_| brush.seed),
            art: brush.art.clone(),
            ..base
        },
    }
}

/// The fill a new closed shape gets (`fillForNewPath`).
pub fn fill_for_new_path(style: &VectorStyle, on: bool, fg: [f32; 3], bg: [f32; 3], opacity: f32) -> Option<PathFill> {
    on.then(|| PathFill { color: if style.fill_from == FillFrom::Bg { bg } else { fg }, opacity, ..Default::default() })
}

/// What the bar shows for a shape: its stroke kind and, for plain, its
/// settings (`styleFromSpec`). `None` when it has no stroke.
pub fn style_from_spec(spec: &PathSpec, fallback: &VectorStyle) -> Option<VectorStyle> {
    let s = spec.stroke.as_ref()?;
    if !s.is_plain() {
        return Some(VectorStyle { stroke: StrokeStyle::Brush, ..fallback.clone() });
    }
    Some(VectorStyle {
        stroke: StrokeStyle::Plain,
        width: s.size,
        cap: s.cap.unwrap_or(LineCap::Round),
        join: s.join.unwrap_or(LineJoin::Round),
        dash: dash_preset_of(s.dash.as_deref(), s.size),
        fill_from: fallback.fill_from,
        start: HeadStyle::of(s.start_head.as_ref()),
        end: HeadStyle::of(s.end_head.as_ref()),
        art: art_of(Some(s)).map(|a| a.id.clone()),
    })
}

/// A selected shape restyled from the bar (`restyleSpec`): the stroke takes
/// the bar's kind and (plain) width, ends, corners and dash; colour,
/// opacity and brush stay. No stroke stays no stroke. Switching to the
/// brush gives a stroke with no seed `seed`, and so does taking `art`, the
/// brush `style.art` names. A shape that has that brush keeps its own copy,
/// with any options changed on it.
pub fn restyle_spec(spec: &PathSpec, style: &VectorStyle, seed: u32, art: Option<&Arc<StrokeArt>>) -> PathSpec {
    let Some(s) = &spec.stroke else { return spec.clone() };
    let stroke = match style.stroke {
        StrokeStyle::Brush => PathStroke {
            kind: None,
            cap: None,
            join: None,
            miter_limit: None,
            dash: None,
            start_head: None,
            end_head: None,
            art: None,
            seed: s.seed.or(Some(seed)),
            ..s.clone()
        },
        StrokeStyle::Plain => {
            let had = s.art.as_ref().filter(|a| Some(&a.id) == style.art.as_ref());
            let art = style.art.as_ref().and(had.or(art)).cloned();
            PathStroke {
                kind: Some(StrokeKind::Plain),
                size: style.width,
                cap: Some(style.cap),
                join: Some(style.join),
                dash: dash_for(style.dash, style.width),
                start_head: style.start.head(),
                end_head: style.end.head(),
                seed: s.seed.or(art.as_ref().map(|_| seed)),
                art,
                ..s.clone()
            }
        }
    };
    PathSpec { stroke: Some(stroke), ..spec.clone() }
}

/// What a recolour does to the fill.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FillChange {
    Keep,
    Remove,
    Set([f32; 3]),
}

/// Recolour a shape (`recolorSpec`): the stroke in `stroke` (when it has
/// one); a new fill keeps the fill's opacity, else the stroke's, else 1.
pub fn recolor_spec(spec: &PathSpec, stroke: Option<[f32; 3]>, fill: FillChange) -> PathSpec {
    let mut out = spec.clone();
    // A new colour ends a global-swatch link (the fill is rebuilt without one).
    if let (Some(c), Some(s)) = (stroke, out.stroke.as_mut()) {
        s.color = c;
        s.swatch = None;
    }
    match fill {
        FillChange::Keep => {}
        FillChange::Remove => out.fill = None,
        FillChange::Set(c) => {
            let opacity = spec.fill.as_ref().map(|f| f.opacity).or(spec.stroke.as_ref().map(|s| s.opacity)).unwrap_or(1.0);
            out.fill = Some(PathFill { color: c, opacity, ..Default::default() });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    //! Ported from `vector-style-store.test.ts`.
    use super::*;

    fn brush() -> BrushRef {
        BrushRef { id: "manga-g-pen".into(), size: 12.0, opacity: 0.8, seed: 7, ..Default::default() }
    }

    #[test]
    fn new_strokes() {
        let d = VectorStyle::default();
        let s = stroke_for_new_path(&d, &brush(), [0.0; 3]);
        assert_eq!(s, PathStroke { brush_id: "manga-g-pen".into(), size: 12.0, opacity: 0.8, seed: Some(7), ..Default::default() });
        let p = VectorStyle {
            stroke: StrokeStyle::Plain,
            width: 3.0,
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            dash: DashPreset::Dash,
            ..d.clone()
        };
        let s = stroke_for_new_path(&p, &brush(), [1.0, 0.0, 0.0]);
        assert_eq!(
            s,
            PathStroke {
                kind: Some(StrokeKind::Plain),
                brush_id: "manga-g-pen".into(),
                size: 3.0,
                color: [1.0, 0.0, 0.0],
                opacity: 0.8,
                cap: Some(LineCap::Butt),
                join: Some(LineJoin::Miter),
                dash: Some(vec![9.0, 6.0]),
                ..Default::default()
            }
        );
        assert_eq!(stroke_for_new_path(&VectorStyle { stroke: StrokeStyle::Plain, ..d.clone() }, &brush(), [0.0; 3]).dash, None);
    }

    #[test]
    fn saved_styles_read_back_safely() {
        let junk: VectorStyle = serde_json::from_str(r#"{"stroke":"plain","width":99999}"#).unwrap();
        assert_eq!(junk.stroke, StrokeStyle::Plain);
        assert_eq!(junk.sane().width, 500.0);
        assert_eq!(VectorStyle { width: -3.0, ..Default::default() }.sane().width, 0.5);
        let back: VectorStyle = serde_json::from_str(&serde_json::to_string(&VectorStyle::default()).unwrap()).unwrap();
        assert_eq!(back, VectorStyle::default());
    }

    #[test]
    fn new_fills() {
        let d = VectorStyle::default();
        assert_eq!(fill_for_new_path(&d, false, [0.0; 3], [1.0; 3], 1.0), None);
        assert_eq!(
            fill_for_new_path(&d, true, [0.0; 3], [1.0; 3], 0.5),
            Some(PathFill { color: [0.0; 3], opacity: 0.5, ..Default::default() })
        );
        let bg = VectorStyle { fill_from: FillFrom::Bg, ..d };
        assert_eq!(fill_for_new_path(&bg, true, [0.0; 3], [1.0; 3], 1.0).map(|f| f.color), Some([1.0; 3]));
    }

    fn plain_spec() -> PathSpec {
        PathSpec {
            stroke: Some(PathStroke {
                kind: Some(StrokeKind::Plain),
                brush_id: "b".into(),
                size: 4.0,
                color: [1.0, 0.0, 0.0],
                opacity: 0.5,
                cap: Some(LineCap::Butt),
                join: Some(LineJoin::Miter),
                dash: Some(vec![12.0, 8.0]),
                ..Default::default()
            }),
            fill: Some(PathFill { color: [0.0, 0.0, 1.0], opacity: 0.7, ..Default::default() }),
            ..Default::default()
        }
    }

    #[test]
    fn the_bar_reads_and_restyles_a_selection() {
        let d = VectorStyle::default();
        let st = style_from_spec(&plain_spec(), &d).unwrap();
        assert_eq!(
            (st.stroke, st.width, st.cap, st.join, st.dash),
            (StrokeStyle::Plain, 4.0, LineCap::Butt, LineJoin::Miter, DashPreset::Dash)
        );
        let mut dot = plain_spec();
        dot.stroke.as_mut().unwrap().dash = Some(vec![4.0, 6.0]);
        assert_eq!(style_from_spec(&dot, &d).unwrap().dash, DashPreset::Dot);
        let brushy = PathSpec { stroke: Some(PathStroke { size: 9.0, ..Default::default() }), ..Default::default() };
        assert_eq!(style_from_spec(&brushy, &d).unwrap().stroke, StrokeStyle::Brush);
        assert_eq!(style_from_spec(&PathSpec::default(), &d), None);

        let wide = restyle_spec(
            &plain_spec(),
            &VectorStyle { stroke: StrokeStyle::Plain, width: 10.0, join: LineJoin::Bevel, ..d.clone() },
            1,
            None,
        );
        let w = wide.stroke.as_ref().unwrap();
        assert_eq!(
            (w.size, w.cap, w.join, w.dash.clone(), w.color, w.opacity),
            (10.0, Some(LineCap::Round), Some(LineJoin::Bevel), None, [1.0, 0.0, 0.0], 0.5)
        );
        assert_eq!(wide.fill, plain_spec().fill);
        let brushed = restyle_spec(&plain_spec(), &d, 42, None);
        let b = brushed.stroke.unwrap();
        assert_eq!((b.kind, b.dash, b.size, b.seed), (None, None, 4.0, Some(42)));
        assert_eq!(restyle_spec(&PathSpec::default(), &d, 1, None), PathSpec::default());
    }

    /// happypaint v0.265.0.
    #[test]
    fn a_brush_is_picked_kept_and_dropped() {
        use onepaint_stroke::art_brush::{ArtChange, ArtKind};
        use onepaint_stroke::art_presets::art_preset;
        let brush_of = |id: &str| art_preset(id).map(Arc::new);
        let pick = |id: &str| VectorStyle { stroke: StrokeStyle::Plain, width: 6.0, art: Some(id.into()), ..Default::default() };
        let restyle = |s: &PathSpec, st: &VectorStyle| {
            let art = st.art.as_deref().and_then(brush_of);
            restyle_spec(s, st, 9, art.as_ref())
        };
        let art = |s: &PathSpec| s.stroke.as_ref().and_then(|s| s.art.clone());
        let taper = pick("builtin:taper");
        let on = restyle(&plain_spec(), &taper);
        assert_eq!((art(&on).unwrap().name.as_str(), on.stroke.as_ref().unwrap().seed), ("Taper", Some(9)));
        assert_eq!(style_from_spec(&on, &taper).unwrap().art, taper.art);
        // Options changed on the shape survive a restyle with the same brush.
        let mut edited = on;
        edited.stroke.as_mut().unwrap().art = Some(Arc::new(art(&edited).unwrap().with(&ArtChange::Flip(true))));
        assert!(art(&restyle(&edited, &VectorStyle { width: 9.0, ..taper.clone() })).unwrap().flip);
        assert_eq!(art(&restyle(&edited, &pick("builtin:dots"))).unwrap().kind, ArtKind::Scatter);
        assert_eq!(art(&restyle(&edited, &VectorStyle { art: None, ..taper.clone() })), None);
        assert_eq!(art(&restyle(&edited, &VectorStyle { stroke: StrokeStyle::Brush, ..taper.clone() })), None);
        let s = stroke_for_new_path(&taper, &BrushRef { art: brush_of("builtin:taper"), ..brush() }, [0.0; 3]);
        assert_eq!((s.art.unwrap().id.as_str(), s.seed), ("builtin:taper", Some(7)));
        // Options are kept in range, and the artwork stays.
        let dots = art_preset("builtin:dots").unwrap();
        let far = dots.with(&ArtChange::Spacing(50.0));
        assert_eq!((far.spacing, &far.shapes), (Some(10.0), &dots.shapes));
        assert_eq!(far.with(&ArtChange::Spacing(1.0)).spacing, None);
    }

    #[test]
    fn recolouring() {
        let r = recolor_spec(&plain_spec(), Some([0.0, 1.0, 0.0]), FillChange::Set([1.0, 1.0, 0.0]));
        assert_eq!(r.stroke.unwrap().color, [0.0, 1.0, 0.0]);
        assert_eq!(r.fill, Some(PathFill { color: [1.0, 1.0, 0.0], opacity: 0.7, ..Default::default() }));
        assert_eq!(recolor_spec(&plain_spec(), None, FillChange::Remove).fill, None);
        assert_eq!(recolor_spec(&plain_spec(), None, FillChange::Keep).fill, plain_spec().fill);
        let no_fill = PathSpec { fill: None, ..plain_spec() };
        assert_eq!(recolor_spec(&no_fill, None, FillChange::Set([1.0; 3])).fill.unwrap().opacity, 0.5);
    }
}
