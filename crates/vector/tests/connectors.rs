#![allow(clippy::unwrap_used)]
//! Ported from happypaint `connectors.test.ts` (v0.254.0, v0.255.0).

use onepaint_stroke::bezier::*;
use onepaint_stroke::connector::*;
use onepaint_vector::connector_jumps::{jump_radius, jumped};
use onepaint_vector::connectors::*;
use onepaint_vector::elbow::{Side, elbow_route};

fn rect(id: &str, x: f64, y: f64, w: f64, h: f64) -> PathSpec {
    let anchors = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]].map(|p| PathAnchor::corner(p[0], p[1])).to_vec();
    PathSpec {
        id: Some(id.into()),
        subpaths: vec![Subpath { closed: true, anchors }],
        fill: Some(PathFill { color: [1.0; 3], opacity: 1.0, ..Default::default() }),
        ..Default::default()
    }
}

/// Segment 1 of a rect is its right side, segment 3 its left.
fn side(id: &str, seg: usize) -> Option<ConnectorEnd> {
    Some(ConnectorEnd { id: id.into(), sub: 0, seg, t: 0.5 })
}

fn join(route: ConnectorRoute, a: &str, b: &str) -> ConnectorSpec {
    ConnectorSpec { route, from: side(a, 1), to: side(b, 3), ..Default::default() }
}

fn conn(id: &str, c: ConnectorSpec, pts: &[Pt]) -> PathSpec {
    PathSpec {
        id: Some(id.into()),
        subpaths: vec![Subpath { closed: false, anchors: pts.iter().map(|p| PathAnchor::corner(p[0], p[1])).collect() }],
        stroke: Some(PathStroke { kind: Some(StrokeKind::Plain), size: 2.0, opacity: 1.0, ..Default::default() }),
        connector: Some(c),
        ..Default::default()
    }
}

fn new_conn(id: &str, c: ConnectorSpec) -> PathSpec {
    conn(id, c, &[[0.0, 0.0], [1.0, 1.0]])
}

fn free(route: ConnectorRoute, jumps: bool) -> ConnectorSpec {
    ConnectorSpec { route, jumps, ..Default::default() }
}

fn pts(s: &PathSpec) -> Vec<Pt> {
    s.subpaths[0].anchors.iter().map(|a| [a.x, a.y]).collect()
}

fn ends(s: &PathSpec) -> [Pt; 2] {
    let p = pts(s);
    [p[0], p[p.len() - 1]].map(|p| p.map(|v| (v * 100.0).round() / 100.0))
}

fn moved(s: &PathSpec, dx: f64, dy: f64) -> PathSpec {
    affine(s, &Affine { e: dx, f: dy, ..Default::default() })
}

/// Each routed in turn, as the tool adds them.
fn routed(mut list: Vec<PathSpec>) -> Vec<PathSpec> {
    for i in 0..list.len() {
        if let Some(r) = route_connector(&list[i], &list, i) {
            list[i] = r;
        }
    }
    list
}

const S: ConnectorRoute = ConnectorRoute::Straight;
const E: ConnectorRoute = ConnectorRoute::Elbow;

/// a and b with a straight connector c between them.
fn joined() -> Vec<PathSpec> {
    routed(vec![rect("a", 0.0, 0.0, 100.0, 60.0), rect("b", 300.0, 0.0, 100.0, 60.0), new_conn("c", join(S, "a", "b"))])
}

fn links(s: &PathSpec) -> [Option<&str>; 2] {
    let c = s.connector.as_ref().unwrap();
    [&c.from, &c.to].map(|e| e.as_ref().map(|e| e.id.as_str()))
}

fn mid(s: &PathSpec) -> Pt {
    let b = shape_box(s).unwrap();
    [b[0] + b[2] / 2.0, b[1] + b[3] / 2.0]
}

#[test]
fn attach_points_and_the_closest_pair() {
    let r = rect("a", 0.0, 0.0, 100.0, 60.0);
    assert_eq!(attach_points(&r).len(), 8);
    let (p, n) = end_point(&r, 0, 1, 0.5).unwrap();
    assert!(p == [100.0, 30.0] && (n[0] - 1.0).abs() < 1e-6);
    assert!((end_point(&r, 0, 3, 0.5).unwrap().1[0] + 1.0).abs() < 1e-6);
    assert!(end_point(&r, 0, 9, 0.0).is_none());
    let pair = closest_pair(&r, "a", &rect("b", 300.0, 0.0, 100.0, 60.0), "b").unwrap();
    assert_eq!(pair.map(Some), [side("a", 1), side("b", 3)]);
}

#[test]
fn curved_and_rounded_routes() {
    let list = routed(vec![
        rect("a", 0.0, 0.0, 100.0, 60.0),
        rect("b", 300.0, 200.0, 100.0, 60.0),
        new_conn("c", join(ConnectorRoute::Curved, "a", "b")),
        new_conn("e", ConnectorSpec { radius: Some(8.0), ..join(E, "a", "b") }),
    ]);
    let a = &list[2].subpaths[0].anchors;
    assert!(a.len() == 2 && a[0].out_x.unwrap() > 0.0 && a[0].out_y.unwrap().abs() < 1e-6 && a[1].in_x.unwrap() < 0.0);
    let e = &list[3].subpaths[0].anchors;
    assert!(e.len() > 2 && e[1..e.len() - 1].iter().all(|a| a.radius == Some(8.0)) && e[0].radius.is_none());
}

#[test]
fn an_elbow_leaves_square_and_steers_around() {
    let p = elbow_route([100.0, 30.0], [300.0, 200.0], &[], Some(Side::Right), Some(Side::Left), &[]);
    assert!(p.windows(2).all(|w| w[0][0] == w[1][0] || w[0][1] == w[1][1]), "{p:?}");
    assert!(p[1][1] == 30.0 && p[1][0] > 100.0);
    let q = p[p.len() - 2];
    assert!(q[1] == 200.0 && q[0] < 300.0);
    let list = routed(vec![
        rect("a", 0.0, 0.0, 100.0, 60.0),
        rect("b", 400.0, 0.0, 100.0, 60.0),
        rect("w", 200.0, -100.0, 60.0, 260.0),
        new_conn("c", join(E, "a", "b")),
    ]);
    assert_eq!(ends(&list[3]), [[100.0, 30.0], [400.0, 30.0]]);
    let p = pts(&list[3]);
    assert!(p.len() > 2);
    for w in p.windows(2) {
        let (x0, x1) = (w[0][0].min(w[1][0]), w[0][0].max(w[1][0]));
        let (y0, y1) = (w[0][1].min(w[1][1]), w[0][1].max(w[1][1]));
        assert!(!(x0 < 260.0 && x1 > 200.0 && y0 < 160.0 && y1 > -100.0), "through the wall: {w:?}");
    }
}

#[test]
fn it_follows_its_shapes() {
    let before = joined();
    assert_eq!(ends(&before[2]), [[100.0, 30.0], [300.0, 30.0]]);
    assert_eq!(settle_connectors(&before, before.clone()), before);
    let mut after = before.clone();
    after[1] = moved(&before[1], 0.0, 100.0);
    let out = settle_connectors(&before, after);
    assert_eq!((ends(&out[2]), links(&out[2])), ([[100.0, 30.0], [300.0, 130.0]], [Some("a"), Some("b")]));
    // Already routed by a live drag: both ends stay.
    assert_eq!(settle_connectors(&before, out.clone()), out);
    // A quarter turn about b's middle: its left middle goes to the top.
    let mut after = before.clone();
    after[1] = affine(&before[1], &Affine { a: 0.0, b: 1.0, c: -1.0, d: 0.0, e: 380.0, f: -320.0 });
    assert_eq!(ends(&settle_connectors(&before, after)[2])[1], [350.0, -20.0]);
    // All moved together.
    let out = settle_connectors(&before, before.iter().map(|s| moved(s, 50.0, 50.0)).collect());
    assert_eq!((ends(&out[2]), links(&out[2])), ([[150.0, 80.0], [350.0, 80.0]], [Some("a"), Some("b")]));
}

#[test]
fn moved_alone_deleted_and_pasted() {
    let before = joined();
    let mut after = before.clone();
    after[2] = moved(&before[2], 0.0, 200.0);
    let out = settle_connectors(&before, after);
    assert_eq!((ends(&out[2]), links(&out[2])), ([[100.0, 230.0], [300.0, 230.0]], [None, None]));
    // b deleted: the end stays and keeps its link; b back, it follows again.
    let without = settle_connectors(&before, vec![before[0].clone(), before[2].clone()]);
    assert_eq!((ends(&without[1]), links(&without[1])[1]), ([[100.0, 30.0], [300.0, 30.0]], Some("b")));
    let back = settle_connectors(&without, vec![before[0].clone(), moved(&before[1], 0.0, 40.0), before[2].clone()]);
    assert_eq!(ends(&back[2]), [[100.0, 30.0], [300.0, 70.0]]);
    let mut after = before.clone();
    after.push(PathSpec { id: Some("c2".into()), ..moved(&before[2], 20.0, 20.0) });
    let out = settle_connectors(&before, after);
    assert!(out[3].connector.is_none() && out[2] == before[2]);
    assert_eq!(ends(&out[3]), [[120.0, 50.0], [320.0, 50.0]]);
}

#[test]
fn a_dragged_end_attaches_where_it_is_dropped() {
    let k = new_conn("k", join(S, "a", "b"));
    let (a, b) = (rect("a", 0.0, 0.0, 100.0, 60.0), rect("b", 400.0, 0.0, 100.0, 60.0));
    let before = routed(vec![a, b, rect("c", 400.0, 300.0, 100.0, 60.0), k]);
    let drop = |p: Pt| {
        let mut after = before.clone();
        after[3] = conn("k", join(S, "a", "b"), &[[100.0, 30.0], p]);
        settle_connectors(&before, after)
    };
    let out = drop([450.0, 320.0]);
    assert!(links(&out[3]) == [Some("a"), Some("c")] && ends(&out[3])[0] == [100.0, 30.0]);
    let out = drop([250.0, 200.0]);
    assert_eq!((links(&out[3]), ends(&out[3])), ([Some("a"), None], [[100.0, 30.0], [250.0, 200.0]]));
}

#[test]
fn glue_points() {
    let r = rect("a", 0.0, 0.0, 100.0, 60.0);
    let g = toggle_glue(&r, [80.0, 61.0], 4.0).unwrap();
    assert_eq!(g.glue.as_ref().unwrap()[0].seg, 2);
    let p = attach_points(&g).into_iter().find(|p| p.glue).unwrap().p;
    assert!((p[0] - 80.0).abs() < 1e-3 && (p[1] - 60.0).abs() < 1e-6);
    assert!(toggle_glue(&r, [50.0, 30.0], 4.0).is_none());
    assert!(toggle_glue(&g, [80.5, 60.0], 4.0).unwrap().glue.is_none());
    // It beats the middles, and follows the shape.
    let pair = closest_pair(&g, "a", &rect("b", 60.0, 200.0, 100.0, 60.0), "b").unwrap();
    assert_eq!((pair[0].seg, pair[0].t), (2, g.glue.as_ref().unwrap()[0].t));
    let m = attach_points(&moved(&g, 10.0, 5.0)).into_iter().find(|p| p.glue).unwrap().p;
    assert!((m[0] - 90.0).abs() < 1e-3 && (m[1] - 65.0).abs() < 1e-6);
}

#[test]
fn a_second_elbow_runs_in_its_own_lane() {
    let list = routed(vec![
        rect("a", 0.0, 0.0, 100.0, 60.0),
        rect("b", 400.0, 0.0, 100.0, 60.0),
        new_conn("c1", join(E, "a", "b")),
        new_conn("c2", join(E, "a", "b")),
    ]);
    assert!(pts(&list[2]).iter().all(|p| p[1] == 30.0));
    assert!(pts(&list[3]).iter().any(|p| (p[1] - 30.0).abs() == 12.0), "{:?}", pts(&list[3]));
}

#[test]
fn the_upper_connector_jumps() {
    let h = conn("h", free(S, false), &[[0.0, 50.0], [200.0, 50.0]]);
    let v = conn("v", free(S, true), &[[100.0, 0.0], [100.0, 120.0]]);
    let list = [h.clone(), v.clone()];
    let out = jumped(&list);
    let r = jump_radius(2.0);
    let a = &out[1].subpaths[0].anchors;
    assert!(out[0] == h && a.len() == 4 && [a[1].y, a[2].y] == [50.0 - r, 50.0 + r]);
    assert!(a[1].out_x.unwrap() < 0.0 && a[2].in_x.unwrap() < 0.0, "left of a vertical run");
    assert_eq!(jumped(&out), out, "once");
    assert!(matches!(jumped(&[h.clone(), conn("v", free(S, false), &pts(&v))]), std::borrow::Cow::Borrowed(_)));
    let below = [v.clone(), h.clone()];
    assert_eq!(pts(&jumped(&below)[0]).len(), 2, "the lower one never jumps");
    // Two lines a lane apart: one jump over both.
    let h2 = conn("h2", free(S, false), &[[0.0, 62.0], [200.0, 62.0]]);
    let both = [h, h2, v];
    let p = pts(&jumped(&both)[2]);
    assert!(p.len() == 4 && [p[1][1], p[2][1]] == [50.0 - r, 62.0 + r]);
}

#[test]
fn a_label_rides_and_slides() {
    let label = ConnectorLabel { text: "Hi".into(), at: 0.5, size: 12.0 };
    let k = new_conn("k", ConnectorSpec { label: Some(label), ..join(S, "a", "b") });
    let mut before = routed(vec![rect("a", 0.0, 0.0, 100.0, 60.0), rect("b", 400.0, 0.0, 100.0, 60.0), k]);
    let glyph = PathSpec { label_for: Some("k".into()), ..rect("L", 0.0, 0.0, 20.0, 10.0) };
    before.push(place_label(&glyph, &before[2]).unwrap());
    // Above by half its height, half the line and a quarter of its size.
    assert_eq!(mid(&before[3]), [250.0, 21.0]);
    let with = |i: usize, s: PathSpec| {
        let mut after = before.clone();
        after[i] = s;
        settle_connectors(&before, after)
    };
    assert!((mid(&with(1, moved(&before[1], 0.0, 100.0))[3])[1] - 21.0).abs() > 1.0);
    let slid = with(3, moved(&before[3], -100.0, 40.0));
    let at = slid[2].connector.as_ref().unwrap().label.as_ref().unwrap().at;
    assert!((at - 1.0 / 6.0).abs() < 1e-3 && (mid(&slid[3])[1] - 21.0).abs() < 1e-6);
    let mut pasted = before.clone();
    pasted.push(PathSpec { id: Some("L2".into()), ..moved(&before[3], 30.0, 30.0) });
    assert!(settle_connectors(&before, pasted)[4].label_for.is_none());
    let gone = settle_connectors(&before, before[..3].to_vec());
    assert!(gone[2].connector.as_ref().unwrap().label.is_none() && links(&gone[2])[0] == Some("a"));
    // A label is nothing to steer around.
    let wall = PathSpec { label_for: Some("x".into()), ..rect("W", 230.0, 25.0, 40.0, 10.0) };
    let list = routed(vec![before[0].clone(), before[1].clone(), wall, new_conn("e", join(E, "a", "b"))]);
    assert!(pts(&list[3]).iter().all(|p| p[1] == 30.0));
}

#[test]
fn the_link_saves_as_happypaint_writes_it() {
    let c = ConnectorSpec { radius: Some(8.0), jumps: true, to: None, ..join(E, "a", "b") };
    let s = PathSpec { label_for: Some("k".into()), glue: Some(vec![GluePoint { sub: 0, seg: 1, t: 0.25 }]), ..new_conn("c", c) };
    let j = serde_json::to_value(&s).unwrap();
    let from = serde_json::json!({"id": "a", "sub": 0, "seg": 1, "t": 0.5});
    assert_eq!(j["connector"], serde_json::json!({"route": "elbow", "from": from, "radius": 8.0, "jumps": true}));
    assert_eq!((&j["labelFor"], &j["glue"]), (&"k".into(), &serde_json::json!([{"sub": 0, "seg": 1, "t": 0.25}])));
    assert_eq!(serde_json::from_value::<PathSpec>(j).unwrap(), s);
}

#[test]
fn fifty_elbows_among_two_hundred_shapes_settle() {
    let mut list: Vec<PathSpec> =
        (0..200).map(|i| rect(&format!("s{i}"), f64::from(i % 20) * 120.0, f64::from(i / 20) * 120.0, 80.0, 60.0)).collect();
    list.extend((0..50).map(|i| new_conn(&format!("c{i}"), join(E, &format!("s{}", i * 3), &format!("s{}", (i * 3 + 23) % 200)))));
    let out = settle_connectors(&list, list.clone());
    assert_eq!(out.len(), 250);
    assert!(out[200..].iter().all(|c| pts(c).windows(2).all(|w| w[0][0] == w[1][0] || w[0][1] == w[1][1])));
}
