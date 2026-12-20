//! Join (happypaint v0.242.0 `join.test.ts`).

use onepaint_stroke::bezier::{AnchorKind, PathAnchor, PathSpec, PathStroke, Subpath, SymbolLink};
use onepaint_vector::join::{close_spec, join_specs, reverse_subpath};

fn c(x: f64, y: f64) -> PathAnchor {
    PathAnchor::corner(x, y)
}
fn open(pts: &[[f64; 2]]) -> PathSpec {
    PathSpec {
        subpaths: vec![Subpath { anchors: pts.iter().map(|p| c(p[0], p[1])).collect(), closed: false }],
        stroke: Some(PathStroke { size: 2.0, ..Default::default() }),
        ..Default::default()
    }
}
fn xy(s: &PathSpec) -> Vec<[f64; 2]> {
    s.subpaths[0].anchors.iter().map(|a| [a.x, a.y]).collect()
}
fn closed_tri() -> PathSpec {
    PathSpec { subpaths: vec![Subpath { anchors: vec![c(0.0, 0.0), c(1.0, 0.0), c(1.0, 1.0)], closed: true }], ..Default::default() }
}

#[test]
fn reverse_swaps_handles_and_twice_is_identity() {
    let sp = Subpath {
        closed: false,
        anchors: vec![
            PathAnchor { kind: AnchorKind::Smooth, out_x: Some(5.0), out_y: Some(0.0), ..c(0.0, 0.0) },
            PathAnchor { in_x: Some(-3.0), in_y: Some(2.0), ..c(10.0, 0.0) },
        ],
    };
    let r = reverse_subpath(&sp);
    assert_eq!(r.anchors[0], PathAnchor { out_x: Some(-3.0), out_y: Some(2.0), ..c(10.0, 0.0) });
    assert_eq!(r.anchors[1], PathAnchor { kind: AnchorKind::Smooth, in_x: Some(5.0), in_y: Some(0.0), ..c(0.0, 0.0) });
    assert_eq!(reverse_subpath(&r), sp);
}

#[test]
fn an_open_path_closes_with_a_straight_side() {
    let r = close_spec(&open(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]])).unwrap();
    assert!(r.subpaths[0].closed);
    assert_eq!(xy(&r), vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]);
    assert_eq!(r.stroke.unwrap().size, 2.0);
}

#[test]
fn touching_ends_merge_keeping_both_handles() {
    let mut s = open(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.2, 0.1]]);
    let a = &mut s.subpaths[0].anchors;
    (a[0].out_x, a[0].out_y) = (Some(4.0), Some(0.0));
    (a[3].in_x, a[3].in_y) = (Some(0.0), Some(4.0));
    let r = close_spec(&s).unwrap();
    assert_eq!(r.subpaths[0].anchors.len(), 3);
    let a0 = r.subpaths[0].anchors[0];
    assert_eq!([a0.in_x, a0.in_y, a0.out_x, a0.out_y], [Some(0.0), Some(4.0), Some(4.0), Some(0.0)]);
}

#[test]
fn closed_or_compound_shapes_are_refused() {
    assert!(close_spec(&closed_tri()).is_err());
    let mut two = open(&[[0.0, 0.0], [1.0, 1.0]]);
    two.subpaths.push(Subpath { anchors: vec![c(5.0, 5.0), c(6.0, 6.0)], closed: false });
    assert!(close_spec(&two).is_err());
}

#[test]
fn end_to_start_concatenates_in_order() {
    let r = join_specs(&open(&[[0.0, 0.0], [10.0, 0.0]]), &open(&[[20.0, 0.0], [30.0, 0.0]])).unwrap();
    assert_eq!(xy(&r), vec![[0.0, 0.0], [10.0, 0.0], [20.0, 0.0], [30.0, 0.0]]);
    assert!(!r.subpaths[0].closed);
}

#[test]
fn nearest_ends_are_found_reversing_as_needed() {
    let r = join_specs(&open(&[[10.0, 0.0], [0.0, 0.0]]), &open(&[[30.0, 0.0], [20.0, 0.0]])).unwrap();
    assert_eq!(xy(&r), vec![[0.0, 0.0], [10.0, 0.0], [20.0, 0.0], [30.0, 0.0]]);
}

#[test]
fn touching_ends_merge_and_the_front_style_wins() {
    let mut front = open(&[[10.0, 0.0], [10.0, 10.0]]);
    front.stroke.as_mut().unwrap().size = 9.0;
    let r = join_specs(&open(&[[0.0, 0.0], [10.0, 0.0]]), &front).unwrap();
    assert_eq!(xy(&r), vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]);
    assert_eq!(r.stroke.unwrap().size, 9.0);
}

#[test]
fn a_closed_shape_cannot_be_joined() {
    assert!(join_specs(&open(&[[0.0, 0.0], [1.0, 0.0]]), &closed_tri()).is_err());
}

#[test]
fn the_result_leaves_any_symbol_instance() {
    let link = SymbolLink { id: "sym".into(), name: String::new(), instance: "i1".into(), transform: Default::default() };
    let front = PathSpec { symbol: Some(link.clone()), id: Some("keep".into()), ..open(&[[10.0, 0.0], [20.0, 0.0]]) };
    let r = join_specs(&open(&[[0.0, 0.0], [10.0, 0.0]]), &front).unwrap();
    assert!(r.symbol.is_none());
    assert_eq!(r.id.as_deref(), Some("keep"));
    let c2 = close_spec(&PathSpec { symbol: Some(link), ..open(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]) }).unwrap();
    assert!(c2.symbol.is_none());
}
