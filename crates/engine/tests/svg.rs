//! SVG export and import (spec 66 V6).

use onepaint_color::Rgba;
use onepaint_engine::{Command, Session};
use onepaint_stroke::bezier::{PathAnchor, PathFill, PathSpec, Subpath};
use onepaint_vector::svg_import::import_svg;

fn square(x: f64, w: f64, color: [f32; 3]) -> PathSpec {
    PathSpec {
        subpaths: vec![Subpath {
            anchors: vec![
                PathAnchor::corner(x, 10.0),
                PathAnchor::corner(x + w, 10.0),
                PathAnchor::corner(x + w, 10.0 + w),
                PathAnchor::corner(x, 10.0 + w),
            ],
            closed: true,
        }],
        fill: Some(PathFill { color, opacity: 1.0, ..Default::default() }),
        ..Default::default()
    }
}

#[test]
fn vector_layers_export_as_paths_and_import_back_in_one_step() {
    let mut s = Session::new(120, 80, Some(Rgba::WHITE));
    s.execute(Command::CreateVectorLayer { name: Some("Shapes".into()) }).unwrap();
    let id = s.active().to_string();
    s.execute(Command::SetPathObjects {
        id,
        specs: vec![square(10.0, 20.0, [1.0, 0.0, 0.0]), square(50.0, 30.0, [0.0, 0.0, 1.0])],
        tree: None,
        live: false,
    })
    .unwrap();
    let svg = s.export_svg().unwrap();
    assert!(svg.contains(r#"width="120" height="80" viewBox="0 0 120 80""#));
    assert!(svg.contains(r#"inkscape:label="Shapes""#));
    assert!(svg.contains(r##"<path d="M10 10 L30 10 L30 30 L10 30 L10 10 Z" fill="#ff0000""##), "{svg}");
    assert!(svg.contains(r#"<image x="0" y="0" width="120" height="80" href="data:image/png;base64,"#), "the white background is pixels");

    // Back in: the same two squares on a new layer, one undo step.
    let mut n = 0;
    let got = import_svg(&svg, &mut || {
        n += 1;
        format!("i{n}")
    })
    .unwrap();
    assert_eq!(got.skipped, 1, "the background image");
    assert_eq!(got.specs.len(), 2);
    assert_eq!(got.specs[1].subpaths[0].anchors[2].x, 80.0);
    let layers = s.doc().root.len();
    let before = s.history_len();
    s.execute(Command::ImportVectorLayer { name: Some("drawing".into()), specs: got.specs, tree: got.tree }).unwrap();
    assert_eq!(s.doc().root.len(), layers + 1);
    assert_eq!(s.doc().layer(s.active()).unwrap().name, "drawing");
    assert_eq!(s.paths(s.active()).len(), 2);
    assert_eq!(s.history_len(), before + 1);
    s.execute(Command::Undo).unwrap();
    assert_eq!(s.doc().root.len(), layers);

    // Artboards crop the view.
    s.execute(Command::SetArtboards {
        artboards: vec![onepaint_doc::artboards::Artboard { id: "b".into(), name: "B".into(), x: 40.0, y: 0.0, width: 60.0, height: 50.0 }],
    })
    .unwrap();
    let boards = s.export_svg_artboards().unwrap();
    assert!(boards[0].1.contains(r#"width="60" height="50" viewBox="40 0 60 50""#));
}

#[test]
fn the_pdf_has_a_page_per_artboard() {
    let mut s = Session::new(144, 72, Some(Rgba::WHITE));
    s.execute(Command::CreateVectorLayer { name: None }).unwrap();
    let id = s.active().to_string();
    s.execute(Command::SetPathObjects { id, specs: vec![square(10.0, 20.0, [1.0, 0.0, 0.0])], tree: None, live: false }).unwrap();
    let pdf = s.export_pdf().unwrap();
    let text = String::from_utf8_lossy(&pdf);
    assert!(text.starts_with("%PDF-1.4"));
    // 144 px at the default DPI.
    let pt = 144.0 / s.doc().dpi * 72.0;
    assert!(text.contains(&format!("/MediaBox [0 0 {}", onepaint_formats::pdf::pdf_num(pt))), "{}", &text[..600]);
    assert!(s.export_pdf_artboards().unwrap().is_none());
    let b = |id: &str, x: f64| onepaint_doc::artboards::Artboard { id: id.into(), name: id.into(), x, y: 0.0, width: 60.0, height: 40.0 };
    s.execute(Command::SetArtboards { artboards: vec![b("a", 0.0), b("b", 70.0)] }).unwrap();
    let pdf = s.export_pdf_artboards().unwrap().unwrap();
    assert!(String::from_utf8_lossy(&pdf).contains("/Count 2"));
    let flat = s.export_pdf_artboards_flat(2.0).unwrap().unwrap();
    let t = String::from_utf8_lossy(&flat);
    assert!(t.contains("/Count 2") && t.contains("/Width 120 /Height 80"));
}
