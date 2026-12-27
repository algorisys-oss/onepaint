//! Open `.happypaint` files and write them again, for
//! `scripts/format-compat/check.ts`: `resave IN_DIR OUT_DIR`.

use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let (Some(from), Some(to)) = (args.next(), args.next()) else { return Err("usage: resave IN_DIR OUT_DIR".into()) };
    for entry in std::fs::read_dir(from)? {
        let path = entry?.path();
        let (true, Some(name)) = (path.extension().is_some_and(|e| e == "happypaint"), path.file_name()) else { continue };
        let result = onepaint_formats::read_happypaint(&std::fs::read(&path)?)
            .and_then(|doc| onepaint_formats::write_happypaint(&doc, None, env!("CARGO_PKG_VERSION")));
        match result {
            Ok(bytes) => std::fs::write(to.join(name), bytes)?,
            Err(e) => eprintln!("{}: {e}", name.to_string_lossy()),
        }
    }
    Ok(())
}
