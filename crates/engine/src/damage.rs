//! Which tiles an edit of the layer tree can change on screen, so that
//! renaming a layer redraws nothing and fading a small one redraws only the
//! tiles it covers.
//!
//! Blending is per pixel: a node changes only the tiles it draws on, however
//! the layers above blend. What reaches further is a layer style (its own
//! node's), a spatial layer (anything under it) and a few things that depend
//! on the tree as a whole; those last redraw everything.

use onepaint_doc::styles::LayerStyles;
use onepaint_doc::{Group, Layer, Node};
use onepaint_raster::{Rect, Surface};
use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::Arc;

/// The tiles that may differ between the trees `a` and `b`; `None`: any.
/// They may lie outside the document.
pub(crate) fn between(a: &[Node], b: &[Node]) -> Option<BTreeSet<(i32, i32)>> {
    let mut d = Damage { rects: Vec::new() };
    d.lists(a, b, 0)?;
    if d.rects.is_empty() {
        return Some(BTreeSet::new());
    }
    // A spatial layer spreads what changes under it, and they stack.
    let spread = spread(a)?.max(spread(b)?);
    Some(d.rects.iter().flat_map(|r| r.inflate(spread).tiles()).collect())
}

/// How far the tree's spatial layers can carry a change, stacked; `None`
/// when that is the whole page, or a knockout or a smart filter makes a
/// change in one place show in another.
fn spread(nodes: &[Node]) -> Option<i32> {
    nodes.iter().try_fold(0i32, |sum, n| {
        let own = match n {
            Node::Group(g) => spread(&g.children)?,
            Node::Layer(l) if l.knockout().is_some() || l.extra.contains_key("filters") => return None,
            Node::Layer(l) => match onepaint_compose::spatial::spatial_kind(l) {
                Some(k) => {
                    let r = l.adjustment.as_ref().map_or(0, |a| onepaint_filters::reach(k, &a.params));
                    (r < onepaint_filters::GLOBAL_REACH).then_some(r)?
                }
                None => 0,
            },
        };
        Some(sum + own)
    })
}

/// Each node with the layers clipped to it.
fn families(nodes: &[Node]) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < nodes.len() {
        let riders = nodes[i + 1..].iter().take_while(|n| matches!(n, Node::Layer(l) if l.clipped)).count();
        out.push(i..i + 1 + riders);
        i += 1 + riders;
    }
    out
}

struct Damage {
    rects: Vec<Rect>,
}

impl Damage {
    /// Compare two sibling lists. `grow`: how far the styled groups around
    /// them draw past their content.
    fn lists(&mut self, a: &[Node], b: &[Node], grow: i32) -> Option<()> {
        // The siblings both start and both end with; what lies between was
        // added, removed or moved.
        let head = a.iter().zip(b).take_while(|(x, y)| x.id() == y.id()).count();
        let tail = a[head..].iter().rev().zip(b[head..].iter().rev()).take_while(|(x, y)| x.id() == y.id()).count();
        let mut hit_a: Vec<bool> = (0..a.len()).map(|i| i >= head && i < a.len() - tail).collect();
        let mut hit_b: Vec<bool> = (0..b.len()).map(|i| i >= head && i < b.len() - tail).collect();
        let pairs = (0..head).map(|i| (i, i)).chain((0..tail).map(|k| (a.len() - tail + k, b.len() - tail + k)));
        for (i, j) in pairs {
            let changed = match (&a[i], &b[j]) {
                (Node::Layer(x), Node::Layer(y)) if same_but_pixels(x, y) => {
                    // Painted on: only the tiles painted, as far as its style
                    // draws. An adjustment's or a fill's own pixels don't show.
                    if x.visible && x.opacity > 0.0 && x.adjustment.is_none() {
                        let grow = grow + reach(x.styles());
                        self.rects.extend(changed_tiles(&x.pixels, &y.pixels).map(|(tx, ty)| Rect::from_tile(tx, ty).inflate(grow)));
                    }
                    false
                }
                (Node::Group(x), Node::Group(y)) if same_group(x, y) => {
                    if x.visible && x.opacity > 0.0 {
                        self.lists(&x.children, &y.children, grow + reach(x.styles()))?;
                    }
                    false
                }
                _ => true,
            };
            (hit_a[i], hit_b[j]) = (changed, changed);
        }
        // A clip family draws as one: any change in it, or in which layers
        // clip to its base, redraws all of it.
        let (fams_a, fams_b) = (families(a), families(b));
        for (nodes, hit, fams, from, others) in [(a, hit_a, &fams_a, b, &fams_b), (b, hit_b, &fams_b, a, &fams_a)] {
            for f in fams {
                let same_ids = |g: &Range<usize>| nodes[f.clone()].iter().map(Node::id).eq(from[g.clone()].iter().map(Node::id));
                let kept = others.iter().any(same_ids);
                if !kept || hit[f.clone()].iter().any(|h| *h) {
                    for n in &nodes[f.clone()] {
                        self.node(n, grow)?;
                    }
                }
            }
        }
        Some(())
    }

    /// Everything `n` draws.
    fn node(&mut self, n: &Node, grow: i32) -> Option<()> {
        if !n.visible() || n.opacity() <= 0.0 {
            return Some(());
        }
        match n {
            // An adjustment or a fill draws anywhere.
            Node::Layer(l) if l.adjustment.is_some() => return None,
            Node::Layer(l) => {
                let grow = grow + reach(l.styles());
                self.rects.extend(l.pixels.tiles().map(|((x, y), _)| Rect::from_tile(x, y).inflate(grow)));
            }
            Node::Group(g) => {
                let grow = grow + reach(g.styles());
                for c in &g.children {
                    self.node(c, grow)?;
                }
            }
        }
        Some(())
    }
}

/// How far past the pixels active styles draw.
fn reach(s: Option<LayerStyles>) -> i32 {
    s.filter(LayerStyles::is_active).map_or(0, |s| s.reach() + 1)
}

/// Whether the two draw alike but for their pixels: everything that shows,
/// so not names, locks and the like.
fn same_but_pixels(a: &Layer, b: &Layer) -> bool {
    a.visible == b.visible
        && a.opacity == b.opacity
        && a.blend_mode == b.blend_mode
        && a.clipped == b.clipped
        && a.inherit_alpha == b.inherit_alpha
        && a.mask_enabled == b.mask_enabled
        && same_opt(&a.mask, &b.mask)
        && same_opt(&a.height, &b.height)
        && a.adjustment == b.adjustment
        && a.extra == b.extra
}

/// Whether two groups treat their children alike.
fn same_group(a: &Group, b: &Group) -> bool {
    a.visible == b.visible && a.opacity == b.opacity && a.blend_mode == b.blend_mode && a.extra == b.extra
}

fn same_opt(a: &Option<Surface>, b: &Option<Surface>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => same_surface(a, b),
        _ => false,
    }
}

/// The very same tiles (an edited tile moves to a new address).
fn same_surface(a: &Surface, b: &Surface) -> bool {
    changed_tiles(a, b).next().is_none()
}

/// The tiles only one of the two has, or that differ.
fn changed_tiles<'a>(a: &'a Surface, b: &'a Surface) -> impl Iterator<Item = (i32, i32)> + 'a {
    let changed = a.tiles().filter(|((x, y), t)| !b.tile(*x, *y).is_some_and(|u| Arc::ptr_eq(t, u)));
    let added = b.tiles().filter(|((x, y), _)| a.tile(*x, *y).is_none());
    changed.chain(added).map(|(k, _)| k)
}
