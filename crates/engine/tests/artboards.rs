//! Artboards (spec 66 V5): stored in `doc.artboards`, one undo step per
//! change, moved and scaled with the canvas, exported one file each.

use onepaint_color::Rgba;
use onepaint_doc::artboards::Artboard;
use onepaint_engine::{Command, Session};
use onepaint_formats::export::{ExportFormat, ExportOptions};

fn board(id: &str, r: [f64; 4]) -> Artboard {
    Artboard { id: id.into(), name: format!("Artboard {id}"), x: r[0], y: r[1], width: r[2], height: r[3] }
}

#[test]
fn boards_undo_follow_the_canvas_and_export() {
    let mut s = Session::new(200, 100, Some(Rgba::WHITE));
    assert!(s.artboards().is_empty());
    s.execute(Command::SetArtboards { artboards: vec![board("a", [0.0, 0.0, 50.0, 40.0]), board("b", [180.0, 10.0, 40.0, 20.0])] })
        .unwrap();
    assert_eq!(s.artboards().len(), 2);
    assert!(s.doc().extra.contains_key("artboards"));
    s.execute(Command::Undo).unwrap();
    assert!(s.artboards().is_empty() && !s.doc().extra.contains_key("artboards"));
    s.execute(Command::Redo).unwrap();
    assert_eq!(s.artboards().len(), 2);

    // A canvas offset moves them; undo puts them back.
    s.execute(Command::ResizeCanvas { width: 300, height: 100, dx: 10, dy: 5 }).unwrap();
    assert_eq!(s.artboards()[0].rect(), [10.0, 5.0, 50.0, 40.0]);
    s.execute(Command::Undo).unwrap();
    assert_eq!(s.artboards()[0].rect(), [0.0, 0.0, 50.0, 40.0]);

    // One file per board, at the board's size; off-canvas parts included.
    let o = ExportOptions { format: ExportFormat::Png, ..Default::default() };
    let files = s.export_artboards(&o).unwrap();
    assert_eq!(files.len(), 2);
    let img = image::load_from_memory(&files[1].1).unwrap();
    assert_eq!((img.width(), img.height()), (40, 20));
    // Its right half is off the canvas: transparent.
    let px = img.to_rgba8();
    assert_eq!(px.get_pixel(5, 5)[3], 255);
    assert_eq!(px.get_pixel(35, 5)[3], 0);
    // @2x: twice the pixels, twice the DPI (the print size stays); scales
    // are whole, 1 to 3.
    let o2 = ExportOptions { format: ExportFormat::Png, scale: 2.0, ..Default::default() };
    let files = s.export_artboards(&o2).unwrap();
    let img = image::load_from_memory(&files[1].1).unwrap();
    assert_eq!((img.width(), img.height()), (80, 40));
    let png = &files[1].1;
    let at = png.windows(4).position(|w| w == b"pHYs").expect("a pHYs chunk") + 4;
    let dpi = f64::from(u32::from_be_bytes([png[at], png[at + 1], png[at + 2], png[at + 3]])) * 0.0254;
    assert!((dpi - 2.0 * s.doc().dpi).abs() < 1.0, "{dpi}");
    let o9 = ExportOptions { format: ExportFormat::Png, scale: 9.0, ..Default::default() };
    let img = image::load_from_memory(&s.export_artboards(&o9).unwrap()[1].1).unwrap();
    assert_eq!(img.width(), 120);
}
