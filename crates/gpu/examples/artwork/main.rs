//! A 50-layer painting and how fast onepaint handles it.
//!
//! `cargo run --release -p onepaint-gpu --example artwork -- make OUT.happypaint`
//! paints a dusk harbour with the real brushes (4096 × 3072) and saves it
//! with a PNG beside it. `-- measure FILE.happypaint` opens a file and times
//! the frames of common actions in a 1920 × 1080 view, and `-- why FILE`
//! lists the layers that keep tiles off the GPU.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod measure;
mod scene;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["make", out] => scene::make(std::path::Path::new(out)),
        ["measure", file, ref sets @ ..] => measure::run(std::path::Path::new(file), sets),
        ["why", file, ref sets @ ..] => measure::why(std::path::Path::new(file), sets),
        _ => {
            eprintln!("usage: artwork make OUT.happypaint | artwork measure|why FILE.happypaint [NAME=LAYER_PROPS_JSON]...");
            std::process::exit(2);
        }
    }
}
