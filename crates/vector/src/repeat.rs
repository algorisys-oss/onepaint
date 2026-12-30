//! Repeat (happypaint `engine/vector/repeat.ts`, v0.264.0; Illustrator's
//! Object ▸ Repeat): live copies of shapes round a centre, in rows and
//! columns, or mirrored.
//!
//! A repeat is a group whose own shapes are the sources. The copies are real
//! shapes in the same group, each marked with the group's id, so everything
//! that draws, exports or hit-tests shapes takes them as they are.
//! [`settle_repeats`] makes them again from the sources after every change to
//! a layer, in the same undo step.
//!
//! The layout lives in the repeat's own space. Each source carries the map
//! from that space to the page (its frame F, kept as an effect, so it follows
//! the source when it is moved, turned or resized). A copy is its source
//! through F·T·F⁻¹, T being the instance's map in repeat space.

use crate::PathSpec;
use crate::blend;
use crate::edit::{self, list_groups};
use crate::tree::{Group, VectorNode, flatten_ids, has_groups};
use onepaint_stroke::bezier::{Affine, Pt, affine, flatten_subpath};
use onepaint_stroke::corners::geometry_of;
use onepaint_stroke::effects::{repeat_frame_of, with_repeat_frame, without_repeat_frame};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

pub const MAX_RADIAL: usize = 64;
pub const MAX_GRID_SIDE: usize = 32;
/// Most instances of a grid.
pub const MAX_INSTANCES: usize = 256;
/// The group's key for its options, and the field of a copy's mark that
/// names the group.
const REPEAT: &str = "repeat";
const COPY: &str = "repeatCopy";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RepeatKind {
    #[default]
    Radial,
    Grid,
    Mirror,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepeatOptions {
    pub kind: RepeatKind,
    /// Radial: instances round the circle, the original included.
    pub count: usize,
    /// Radial: from the sources' box centre down to the circle's centre.
    pub radius: f64,
    pub cols: usize,
    pub rows: usize,
    /// Grid: between neighbouring instances' boxes.
    pub gap_x: f64,
    pub gap_y: f64,
    /// Mirror: the axis, this far past the sources' right edge.
    pub offset: f64,
    /// Mirror: the axis' tilt from upright, degrees.
    pub angle: f64,
}

impl Default for RepeatOptions {
    fn default() -> Self {
        let kind = RepeatKind::Radial;
        Self { kind, count: 8, radius: 100.0, cols: 3, rows: 3, gap_x: 20.0, gap_y: 20.0, offset: 20.0, angle: 0.0 }
    }
}

impl RepeatOptions {
    /// From a file: numbers brought into range, an unknown kind is radial.
    fn from_json(v: &Value) -> Option<Self> {
        let v = v.as_object()?;
        let d = Self::default();
        let num =
            |k: &str, lo: f64, hi: f64, or: f64| v.get(k).and_then(Value::as_f64).filter(|n| n.is_finite()).unwrap_or(or).clamp(lo, hi);
        // Halves round up, as in JS.
        let int = |k: &str, lo: usize, hi: usize, or: usize| (num(k, lo as f64, hi as f64, or as f64) + 0.5).floor() as usize;
        let cols = int("cols", 1, MAX_GRID_SIDE, d.cols);
        let rows = int("rows", 1, MAX_GRID_SIDE, d.rows).min(MAX_INSTANCES / cols);
        Some(Self {
            kind: v.get("kind").and_then(|k| RepeatKind::deserialize(k).ok()).unwrap_or_default(),
            count: int("count", 2, MAX_RADIAL, d.count),
            radius: num("radius", 0.0, 1e6, d.radius),
            cols,
            rows: if cols * rows < 2 { 2 } else { rows },
            gap_x: num("gapX", -1e6, 1e6, d.gap_x),
            gap_y: num("gapY", -1e6, 1e6, d.gap_y),
            offset: num("offset", -1e6, 1e6, d.offset),
            angle: num("angle", -360.0, 360.0, d.angle),
        })
    }

    /// The options with `patch`'s keys in place of theirs, cleaned.
    fn patched(&self, patch: &Value) -> Option<Self> {
        let mut v = serde_json::to_value(self).ok()?;
        for (k, x) in patch.as_object().into_iter().flatten() {
            v[k] = x.clone();
        }
        Self::from_json(&v)
    }
}

/// The options of a repeat group; `None` when it isn't one.
pub fn repeat_of(group: &Group) -> Option<RepeatOptions> {
    RepeatOptions::from_json(group.extra.get(REPEAT)?)
}

fn set_repeat(group: &mut Group, o: &RepeatOptions) {
    group.extra.insert(REPEAT.into(), serde_json::to_value(o).unwrap_or_default());
}

/// The repeat group a copy belongs to; `None` for an ordinary shape.
pub fn copy_of(s: &PathSpec) -> Option<&str> {
    s.extra.get(COPY)?.get(REPEAT)?.as_str()
}

pub fn is_copy(s: &PathSpec) -> bool {
    s.extra.contains_key(COPY)
}

/// The group that made this shape: a blend's step or a repeat's copy.
pub fn made_by(s: &PathSpec) -> Option<&str> {
    blend::step_of(s).or_else(|| copy_of(s))
}

/// Is this shape made from others, so an edit to it alone doesn't last?
pub fn is_made(s: &PathSpec) -> bool {
    blend::is_step(s) || is_copy(s)
}

fn without_mark(s: &PathSpec) -> PathSpec {
    let mut s = s.clone();
    s.extra.remove(COPY);
    s
}

/// [`crate::select::replace_objects`] for shapes. What is made from a blend's
/// steps or a repeat's copies is plain, with ids of its own: under a made
/// shape's mark, or in the place of an end or a source, the next settling
/// would take it away or make it over again.
pub fn replace_shapes(paths: &[PathSpec], selected: &[usize], added: &[PathSpec], front: bool) -> (Vec<PathSpec>, Vec<usize>) {
    if !selected.iter().filter_map(|&i| paths.get(i)).any(is_made) {
        return crate::select::replace_objects(paths, selected, added, front);
    }
    let mut all = paths.to_vec();
    all.extend(added.iter().map(|s| {
        let mut s = without_repeat_frame(s);
        s.id = None;
        s.extra.remove(COPY);
        s.extra.remove("blendStep");
        s
    }));
    crate::tree::ensure_shape_ids(&mut all);
    let added = all.split_off(paths.len());
    crate::select::replace_objects(&all, selected, &added, front)
}

// ── The layout ──

/// The sources' outline box in repeat space, `[x, y, w, h]`; `inv` maps the
/// page there.
fn source_box(sources: &[&PathSpec], inv: &Affine) -> Option<[f64; 4]> {
    let mut b: Option<[f64; 4]> = None;
    for s in sources {
        for sub in geometry_of(&affine(&without_repeat_frame(s), inv)).iter() {
            for [x, y] in flatten_subpath(sub, 2.0) {
                b = Some(b.map_or([x, y, x, y], |b| [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)]));
            }
        }
    }
    b.map(|[x0, y0, x1, y1]| [x0, y0, x1 - x0, y1 - y0])
}

fn rotation(a: f64, [x, y]: Pt) -> Affine {
    let (sin, cos) = a.sin_cos();
    Affine { a: cos, b: sin, c: -sin, d: cos, e: x - cos * x + sin * y, f: y - sin * x - cos * y }
}

/// Across the line through a point at angle `phi` from the x-axis.
fn reflection(phi: f64, [x, y]: Pt) -> Affine {
    let (s, c) = (2.0 * phi).sin_cos();
    Affine { a: c, b: s, c: s, d: -c, e: x - c * x - s * y, f: y - s * x + c * y }
}

/// Each copy's map in repeat space, in stacking order; the original is not
/// among them.
fn instance_maps(o: &RepeatOptions, [x, y, w, h]: [f64; 4]) -> Vec<Affine> {
    match o.kind {
        RepeatKind::Radial => {
            let centre = [x + w / 2.0, y + h / 2.0 + o.radius];
            (1..o.count).map(|k| rotation(k as f64 / o.count as f64 * std::f64::consts::TAU, centre)).collect()
        }
        RepeatKind::Grid => (1..o.cols * o.rows)
            .map(|k| {
                let (i, j) = ((k % o.cols) as f64, (k / o.cols) as f64);
                Affine { e: i * (w + o.gap_x), f: j * (h + o.gap_y), ..Default::default() }
            })
            .collect(),
        RepeatKind::Mirror => {
            vec![reflection(std::f64::consts::FRAC_PI_2 + o.angle.to_radians(), [x + w + o.offset, y + h / 2.0])]
        }
    }
}

/// The copies of `sources`: per instance, one per source. They have no ids,
/// and none of the links that would have another pass move or remake them.
pub fn repeat_copies(sources: &[&PathSpec], o: &RepeatOptions) -> Vec<Vec<PathSpec>> {
    let first = sources.iter().find_map(|s| repeat_frame_of(s)).unwrap_or_default();
    let Some(bx) = first.inverse().and_then(|inv| source_box(sources, &inv)) else { return Vec::new() };
    // Each source with its frame there and back.
    let framed: Vec<(PathSpec, Affine, Affine)> = sources
        .iter()
        .filter_map(|s| {
            let f = repeat_frame_of(s).unwrap_or(first);
            let mut plain = without_repeat_frame(s);
            (plain.id, plain.connector, plain.label_for, plain.glue, plain.symbol) = Default::default();
            plain.extra.remove("blendStep");
            Some((plain, f, f.inverse()?))
        })
        .collect();
    let copy = |t: &Affine| framed.iter().map(|(s, f, inv)| affine(s, &f.then_after(&t.then_after(inv)))).collect();
    instance_maps(o, bx).iter().map(copy).collect()
}

// ── Settling a layer ──

struct Settler<'a> {
    by_id: HashMap<&'a str, &'a PathSpec>,
    /// The repeat groups in the tree.
    live: HashSet<String>,
    made: HashMap<String, PathSpec>,
}

impl Settler<'_> {
    /// The tree with every repeat's copies made again after its own shapes.
    /// Inner repeats first, so an outer one copies their copies too. A repeat
    /// left with no source goes.
    fn rebuild(&mut self, nodes: &[VectorNode]) -> Vec<VectorNode> {
        let mut out = Vec::with_capacity(nodes.len());
        for n in nodes {
            match n {
                VectorNode::Shape { id } => {
                    let old = self.by_id.get(id.as_str()).and_then(|s| copy_of(s)).is_some_and(|g| self.live.contains(g));
                    if !old {
                        out.push(n.clone());
                    }
                }
                VectorNode::Group { group, children } => {
                    let mut kids = self.rebuild(children);
                    if kids.is_empty() {
                        continue;
                    }
                    if let Some(o) = repeat_of(group) {
                        self.repeat(&group.id, &o, &mut kids);
                    }
                    out.push(VectorNode::Group { group: group.clone(), children: kids });
                }
            }
        }
        out
    }

    fn repeat(&mut self, gid: &str, o: &RepeatOptions, kids: &mut Vec<VectorNode>) {
        let ids = flatten_ids(kids);
        let sources: Vec<&PathSpec> =
            ids.iter().filter_map(|id| self.made.get(id).or_else(|| self.by_id.get(id.as_str()).copied())).collect();
        for (k, inst) in repeat_copies(&sources, o).into_iter().enumerate() {
            for (j, mut s) in inst.into_iter().enumerate() {
                let id = format!("{gid}~r{}~{j}", k + 1);
                s.id = Some(id.clone());
                s.extra.insert(COPY.into(), json!({ REPEAT: gid }));
                kids.push(VectorNode::Shape { id: id.clone() });
                self.made.insert(id, s);
            }
        }
    }
}

/// Make every repeat's copies again from its sources. A copy whose repeat is
/// gone becomes a plain shape. `None` when nothing changes.
///
/// `tree` and `paths` are in step (`reconcile_tree`), and blends are settled
/// (`settle_blends`), so a repeated blend copies its fresh steps.
pub fn settle_repeats(tree: Option<&[VectorNode]>, paths: &[PathSpec]) -> Option<(Option<Vec<VectorNode>>, Vec<PathSpec>)> {
    let live: HashSet<String> = list_groups(tree).into_iter().filter(|g| repeat_of(&g.group).is_some()).map(|g| g.group.id).collect();
    if live.is_empty() && !paths.iter().any(is_copy) {
        return None;
    }
    let by_id = paths.iter().filter_map(|p| Some((p.id.as_deref()?, p))).collect();
    let mut s = Settler { by_id, live, made: HashMap::new() };
    let plain = |p: &PathSpec| if is_copy(p) { without_mark(p) } else { p.clone() };
    let next = tree.map(|t| s.rebuild(t));
    let out: Vec<PathSpec> = match &next {
        Some(t) => {
            let (made, by_id) = (&mut s.made, &s.by_id);
            flatten_ids(t).iter().filter_map(|id| made.remove(id).or_else(|| by_id.get(id.as_str()).map(|p| plain(p)))).collect()
        }
        None => paths.iter().map(plain).collect(),
    };
    let next = next.filter(|t| has_groups(Some(t)));
    (out != paths || next.as_deref() != tree).then_some((next, out))
}

// ── Commands ──

/// What the Repeat tool and its bar do (happypaint `repeatOp`, whose
/// recordings hold it as JSON).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum RepeatOp {
    /// The shapes at `indices` (within group `scope`) become the sources.
    Make {
        indices: Vec<usize>,
        #[serde(default)]
        scope: Option<String>,
        /// Changes to the options that fit the shapes.
        #[serde(default)]
        options: Value,
    },
    /// Change some of the options.
    Options { group: String, patch: Value },
    /// The copies go; the sources stay grouped.
    Release { group: String },
    /// The copies become plain shapes.
    Expand { group: String },
}

/// A layer after a [`RepeatOp`]; its copies are not settled yet.
#[derive(Debug)]
pub struct Repeated {
    pub tree: Vec<VectorNode>,
    pub paths: Vec<PathSpec>,
    /// The repeat's group.
    pub group: String,
}

/// Do `op` on a layer whose shapes all have ids. `None` when it changes
/// nothing or can't be done.
pub fn run(tree: Option<&[VectorNode]>, paths: &[PathSpec], op: &RepeatOp) -> Option<Repeated> {
    let tree = edit::tree_of(tree, paths);
    let gid = match op {
        RepeatOp::Make { indices, scope, options } => return make(&tree, paths, indices, scope.as_deref(), options),
        RepeatOp::Options { group, .. } | RepeatOp::Release { group } | RepeatOp::Expand { group } => group.as_str(),
    };
    let entry = list_groups(Some(&tree)).into_iter().find(|g| g.group.id == gid)?;
    let o = repeat_of(&entry.group)?;
    if let RepeatOp::Options { patch, .. } = op {
        let next = o.patched(patch).filter(|next| *next != o)?;
        let tree = edit::patch_group(&tree, gid, &|g| set_repeat(g, &next))?;
        return Some(Repeated { tree, paths: paths.to_vec(), group: gid.into() });
    }
    let tree = edit::patch_group(&tree, gid, &|g| {
        g.extra.remove(REPEAT);
    })?;
    let under: HashSet<&str> = entry.ids.iter().map(String::as_str).collect();
    let keep = matches!(op, RepeatOp::Expand { .. });
    let one = |s: &PathSpec| match copy_of(s) == Some(gid) {
        true => keep.then(|| without_mark(s)),
        false if s.id.as_deref().is_some_and(|id| under.contains(id)) => Some(without_repeat_frame(s)),
        false => Some(s.clone()),
    };
    Some(Repeated { tree, paths: paths.iter().filter_map(one).collect(), group: gid.into() })
}

fn make(tree: &[VectorNode], paths: &[PathSpec], indices: &[usize], scope: Option<&str>, options: &Value) -> Option<Repeated> {
    let picked: Vec<&PathSpec> = indices.iter().filter_map(|&i| paths.get(i)).filter(|s| !is_made(s) && s.id.is_some()).collect();
    if picked.is_empty() {
        return None;
    }
    // Sized to the shapes, so the copies start apart.
    let size = source_box(&picked, &Affine::default()).map_or(100.0, |b| b[2].max(b[3]).max(1.0));
    let part = |k: f64| (size * k + 0.5).floor().max(1.0);
    let fit = RepeatOptions { radius: part(1.5), gap_x: part(0.25), gap_y: part(0.25), offset: part(0.25), ..Default::default() };
    let name = format!("Repeat {}", list_groups(Some(tree)).iter().filter(|g| repeat_of(&g.group).is_some()).count() + 1);
    // Unused in the whole layer, not only within the scope.
    let mut group = Group { id: edit::fresh_group_id(tree), name, ..Default::default() };
    set_repeat(&mut group, &fit.patched(options)?);
    let id = group.id.clone();
    let ids: HashSet<String> = picked.iter().filter_map(|s| s.id.clone()).collect();
    let tree = edit::map_scope(tree, scope, |items| edit::group_items(items, &ids, group).map(|(next, _)| next))?;
    // Everything in the new group is a source, whole groups included.
    let under = list_groups(Some(&tree)).into_iter().find(|g| g.group.id == id)?.ids;
    let under: HashSet<&str> = under.iter().map(String::as_str).collect();
    let source = |s: &PathSpec| !is_made(s) && s.id.as_deref().is_some_and(|id| under.contains(id));
    let framed = |s: &PathSpec| if source(s) { with_repeat_frame(s, &Affine::default()) } else { s.clone() };
    Some(Repeated { paths: paths.iter().map(framed).collect(), tree, group: id })
}

/// A repeat a selection is in.
#[derive(Clone, Debug)]
pub struct Found {
    pub group: Group,
    pub options: RepeatOptions,
    /// Every shape in the group.
    pub ids: Vec<String>,
}

/// The innermost repeat holding one of the shapes at `sel`.
pub fn selected_repeat(tree: Option<&[VectorNode]>, paths: &[PathSpec], sel: &[usize]) -> Option<Found> {
    let sel: HashSet<&str> = sel.iter().filter_map(|&i| paths.get(i)?.id.as_deref()).collect();
    let holding = list_groups(tree).into_iter().filter(|g| g.ids.iter().any(|id| sel.contains(id.as_str())));
    let mut best: Option<(usize, Found)> = None;
    for g in holding {
        if let Some(options) = repeat_of(&g.group)
            && best.as_ref().is_none_or(|b| g.depth > b.0)
        {
            best = Some((g.depth, Found { options, group: g.group, ids: g.ids }));
        }
    }
    best.map(|b| b.1)
}

/// The source a copy was made from (its id ends `~r<instance>~<source>`), or
/// `i` itself for any other shape. A copy of a copy goes back to the first.
pub fn source_of(tree: Option<&[VectorNode]>, paths: &[PathSpec], mut i: usize) -> usize {
    if !paths.get(i).is_some_and(is_copy) {
        return i;
    }
    let groups = list_groups(tree);
    let at: HashMap<&str, usize> = paths.iter().enumerate().filter_map(|(k, p)| Some((p.id.as_deref()?, k))).collect();
    let step = |i: usize| {
        let gid = copy_of(&paths[i])?;
        let nth: usize = paths[i].id.as_deref()?.rsplit_once('~')?.1.parse().ok()?;
        let g = groups.iter().find(|g| g.group.id == gid)?;
        g.ids.iter().filter_map(|id| at.get(id.as_str()).copied()).filter(|&k| copy_of(&paths[k]) != Some(gid)).nth(nth)
    };
    // As many hops as there can be groups inside each other.
    for _ in 0..=groups.len() {
        match step(i) {
            Some(k) => i = k,
            None => break,
        }
    }
    i
}
