//! SVG and PDF (spec 66 V6): File ▸ Import SVG as vector layer, the
//! Export dialog's SVG and PDF, and artboards as SVG and PDF.

use crate::App;
use onepaint_engine::Command;
use onepaint_engine::vector::svg_import::{SvgImportError, import_svg};
use onepaint_stroke::bezier::{Affine, affine};

/// The Export dialog's vector formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vector {
    Svg,
    Pdf,
}

/// The Export dialog's PDF note.
pub const PDF_NOTE: &str = "PDF (full size, page size from the drawing's DPI) — vector layers drawn with Plain strokes and fills become real paths, with their gradients; every other layer (paint, text, Brush strokes) goes in as its pixels. Keeps opacity, blend modes, masks and clipping masks. For print, a logo hand-off or Illustrator.";

/// The Export dialog's SVG note.
pub const NOTE: &str = "SVG (full size) — vector layers drawn with Plain strokes and fills become editable shapes; every other layer, and a vector layer with Brush strokes, goes in as its pixels. Keeps layers, groups, opacity, blend modes, hidden layers, masks and clipping masks. Opens in Illustrator, Inkscape, Figma and browsers.";

fn fresh() -> String {
    onepaint_doc::new_id()
}

/// Import SVG `text` as a new vector layer named `name`, scaled down from
/// the top-left to fit the canvas; says what happened.
pub fn import_text(app: &mut App, text: &str, name: &str, now: f64) {
    let got = match import_svg(text, &mut fresh) {
        Ok(g) => g,
        Err(SvgImportError::NotSvg) => return app.notify("That file is not an SVG drawing", now),
    };
    if got.specs.is_empty() {
        let msg =
            if got.skipped > 0 { "No shapes to import — that SVG holds only text or images" } else { "No shapes found in that SVG" };
        return app.notify(msg, now);
    }
    let d = app.session.doc();
    let (dw, dh) = (f64::from(d.width), f64::from(d.height));
    let k = match (got.width > 0.0, got.height > 0.0) {
        (true, true) => 1f64.min(dw / got.width).min(dh / got.height),
        _ => 1.0,
    };
    let specs = if k < 1.0 {
        let m = Affine { a: k, d: k, ..Affine::default() };
        got.specs.iter().map(|s| affine(s, &m)).collect()
    } else {
        got.specs
    };
    let n = specs.len();
    let name = if name.trim().is_empty() { "SVG".to_string() } else { name.trim().to_string() };
    if let Err(e) = app.session.execute(Command::ImportVectorLayer { name: Some(name), specs, tree: got.tree }) {
        return app.notify(format!("Import failed: {e}"), now);
    }
    let plural = |c: usize| if c == 1 { "" } else { "s" };
    let mut msg = format!("Imported {n} shape{}", plural(n));
    if k < 1.0 {
        msg.push_str(&format!(", scaled to {}% to fit", (k * 100.0).round()));
    }
    if got.skipped > 0 {
        msg.push_str(&format!(" ({} text / image item{} skipped)", got.skipped, plural(got.skipped)));
    }
    app.notify(msg, now);
}

/// File ▸ Import SVG as vector layer…
pub fn import_file(app: &mut App, now: f64) {
    // Asked before the file picker (happypaint svg-import-action.ts).
    if !app.require(onepaint_licence::features::Feature::SvgImport) {
        return;
    }
    let Some(path) = crate::stall::file_dialog().add_filter("SVG image", &["svg"]).pick_file() else { return };
    let name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    match std::fs::read(&path) {
        Ok(bytes) => import_text(app, &String::from_utf8_lossy(&bytes), &name, now),
        Err(e) => app.notify(format!("Couldn't open that file: {e}"), now),
    }
}

/// The Export dialog's SVG.
pub fn export_file(app: &mut App, now: f64) {
    let Some(path) =
        crate::stall::file_dialog().add_filter("SVG image", &["svg"]).set_file_name(format!("{}.svg", app.session.doc().name)).save_file()
    else {
        return;
    };
    match app
        .session
        .export_svg()
        .map_err(|e| e.to_string())
        .and_then(|s| onepaint_formats::write_atomic(&path, s.as_bytes()).map_err(|e| e.to_string()))
    {
        Ok(()) => app.notify(format!("Exported {}", path.display()), now),
        Err(e) => app.notify(format!("Export failed: {e}"), now),
    }
}

/// File ▸ Export artboards as SVG: one file per board into a folder.
pub fn export_artboards(app: &mut App, now: f64) {
    if app.session.artboards().is_empty() {
        return app.notify("No artboards to export", now);
    }
    let Some(dir) = crate::stall::file_dialog().set_title("Export artboards to").pick_folder() else { return };
    match app.session.export_svg_artboards() {
        Ok(files) => {
            let names = crate::artboard_tool::file_names(&files.iter().map(|(b, _)| b.clone()).collect::<Vec<_>>());
            let written =
                files.iter().zip(names).filter(|((_, svg), stem)| std::fs::write(dir.join(format!("{stem}.svg")), svg).is_ok()).count();
            app.notify(format!("Exported {written} artboard{}", if written == 1 { "" } else { "s" }), now);
        }
        Err(e) => app.notify(format!("Export failed: {e}"), now),
    }
}

fn save(app: &mut App, bytes: Result<Vec<u8>, String>, ext: &str, label: &str, stem: &str, now: f64) {
    let bytes = match bytes {
        Ok(b) => b,
        Err(e) => return app.notify(format!("Export failed: {e}"), now),
    };
    let Some(path) = crate::stall::file_dialog().add_filter(label, &[ext]).set_file_name(format!("{stem}.{ext}")).save_file() else {
        return;
    };
    match onepaint_formats::write_atomic(&path, &bytes) {
        Ok(()) => app.notify(format!("Exported {}", path.display()), now),
        Err(e) => app.notify(format!("Export failed: {e}"), now),
    }
}

/// The Export dialog's PDF.
pub fn export_pdf(app: &mut App, now: f64) {
    let stem = app.session.doc().name.clone();
    let bytes = app.session.export_pdf().map_err(|e| e.to_string());
    save(app, bytes, "pdf", "PDF document", &stem, now);
}

/// File ▸ Export artboards as PDF: one page per board (`flat`: each board
/// as a picture on white, at the artboard export scale: the image
/// resolution goes up, the page size stays).
pub fn export_artboards_pdf(app: &mut App, flat: bool, now: f64) {
    let k = if flat { app.canvas.boards.scale() } else { 1 };
    let suffix = crate::artboard_tool::scale_suffix(k);
    let r = if flat { app.session.export_pdf_artboards_flat(f64::from(k)) } else { app.session.export_pdf_artboards() };
    match r {
        Ok(None) => app.notify("No artboards to export", now),
        Ok(Some(bytes)) => {
            let boards = app.session.artboards();
            let stem = match boards.as_slice() {
                [one] => crate::artboard_tool::file_names(std::slice::from_ref(one)).remove(0) + &suffix,
                _ => format!("{}-artboards{suffix}", app.session.doc().name),
            };
            save(app, Ok(bytes), "pdf", "PDF document", &stem, now);
        }
        Err(e) => app.notify(format!("Export failed: {e}"), now),
    }
}
