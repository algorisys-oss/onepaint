#![allow(clippy::unwrap_used)]
use onepaint_color::Rgba;
use onepaint_doc::*;
use onepaint_formats::*;
use onepaint_raster::Surface;
use std::path::PathBuf;

#[test]
fn header_bytes() {
    assert_eq!(header(6, 0, 1234), [0x48, 0x50, 0x4E, 0x54, 0x06, 0x00, 0x00, 0x00, 0xD2, 0x04, 0x00, 0x00]);
    assert_eq!(header(9, FLAG_CHECKSUMS, 1)[6..8], [0x01, 0x00]);
}

#[test]
fn rejects_bad_magic_version_and_bounds() {
    assert!(matches!(read_happypaint(b"NOPE00000000"), Err(FormatError::BadMagic)));
    let mut next = header(VERSION + 1, 0, 0).to_vec();
    next.extend_from_slice(&[0; 4]);
    assert!(matches!(read_happypaint(&next), Err(FormatError::UnsupportedVersion(v)) if v == VERSION + 1));
    assert!(read_happypaint(&header(9, 0, 999)).is_err());
    // A manifest whose chunk ref runs past EOF opens with that part blank
    // (a file cut short), never a panic.
    let json = br#"{"app":"t","doc":{"id":"d","name":"n","width":4,"height":4,"createdAt":0,"updatedAt":0},
      "nodes":[{"id":"l","name":"L","visible":true,"opacity":1,"blendMode":"normal","tiles":[{"key":0,"chunk":{"offset":0,"len":99}}]}]}"#;
    let z = deflate_raw(json);
    let mut f = header(9, 0, z.len() as u32).to_vec();
    f.extend_from_slice(&z);
    assert!(read_happypaint(&f).unwrap().root[0].as_layer().unwrap().pixels.tile_count() == 0);
}

fn fill(s: &mut Surface, x0: i32, y0: i32, w: i32, h: i32, p: [f32; 4]) {
    for y in y0..y0 + h {
        for x in x0..x0 + w {
            s.set(x, y, p);
        }
    }
}

#[test]
fn round_trip_tree_pixels_and_extras() {
    let mut d = Document::new(300, 280, Some(Rgba::WHITE));
    d.name = "Round trip".into();
    d.extra.insert("guides".into(), serde_json::json!({"visible": true}));
    let mut g = Group::new("Group");
    g.opacity = 0.5;
    g.blend_mode = BlendMode::Screen;
    let mut a = Layer::new("A");
    fill(&mut a.pixels, 10, 10, 20, 20, Rgba::new(1.0, 0.5, 0.0, 1.0).to_linear_premul());
    fill(&mut a.pixels, 260, 260, 20, 20, Rgba::new(0.0, 0.0, 1.0, 0.5).to_linear_premul());
    a.extra.insert("colorLabel".into(), serde_json::json!("red"));
    let mut m = Surface::new();
    fill(&mut m, 0, 0, 300, 280, [1.0, 1.0, 1.0, 1.0]);
    fill(&mut m, 0, 0, 15, 280, [0.5, 0.5, 0.5, 1.0]);
    a.mask = Some(m);
    a.mask_enabled = false;
    let mut c = Layer::new("Clip");
    c.clipped = true;
    c.alpha_lock = true;
    fill(&mut c.pixels, 0, 0, 5, 5, [0.0, 1.0, 0.0, 1.0]);
    c.chunks.insert("height".into(), vec![1, 2, 3]);
    g.children.push(Node::Layer(a));
    g.children.push(Node::Layer(c));
    d.root.push(Node::Group(g));

    let bytes = write_happypaint(&d, Some(&[0xFF, 0xD8, 0xFF, 0xD9]), "test").unwrap();
    let r = read_happypaint(&bytes).unwrap();
    assert_eq!((r.name.as_str(), r.width, r.height), ("Round trip", 300, 280));
    assert_eq!(r.extra.get("guides"), d.extra.get("guides"));
    assert_eq!(r.root.len(), 3);
    let g2 = r.root[2].as_group().unwrap();
    assert_eq!((g2.opacity, g2.blend_mode), (0.5, BlendMode::Screen));
    let a2 = g2.children[0].as_layer().unwrap();
    assert_eq!(a2.extra.get("colorLabel"), Some(&serde_json::json!("red")));
    assert!(!a2.mask_enabled);
    let mk = a2.mask.as_ref().unwrap();
    assert!((mk.get(5, 5)[0] - 0.5).abs() < 0.01 && (mk.get(100, 5)[0] - 1.0).abs() < 0.01);
    let orig = Rgba::new(1.0, 0.5, 0.0, 1.0).to_linear_premul();
    let got = a2.pixels.get(15, 15);
    for i in 0..4 {
        assert!((got[i] - orig[i]).abs() < 0.01, "{got:?} vs {orig:?}");
    }
    let semi = a2.pixels.get(270, 270);
    assert!((semi[3] - 0.5).abs() < 0.01 && (semi[2] - 0.5).abs() < 0.01, "{semi:?}");
    assert_eq!(a2.pixels.get(100, 100), [0.0; 4]);
    let c2 = g2.children[1].as_layer().unwrap();
    assert!(c2.clipped && c2.alpha_lock);
    assert_eq!(c2.chunks.get("height"), Some(&vec![1, 2, 3]));
    // Thumbnail is the first chunk.
    assert_eq!(read_thumbnail(&bytes).unwrap(), Some(vec![0xFF, 0xD8, 0xFF, 0xD9]));
}

#[test]
fn identical_tiles_are_deduplicated() {
    let mut d = Document::new(512, 256, None);
    let l = d.root[0].as_layer_mut().unwrap();
    fill(&mut l.pixels, 0, 0, 512, 256, [0.25, 0.25, 0.25, 1.0]);
    let one = write_happypaint(&d, None, "t").unwrap();
    let mut d1 = Document::new(256, 256, None);
    fill(&mut d1.root[0].as_layer_mut().unwrap().pixels, 0, 0, 256, 256, [0.25, 0.25, 0.25, 1.0]);
    let single = write_happypaint(&d1, None, "t").unwrap();
    // The second identical tile adds only a manifest entry, not a second PNG.
    assert!(one.len() < single.len() + 200, "{} vs {}", one.len(), single.len());
}

#[test]
fn srgb8_encoding_rules() {
    assert_eq!(premul_linear_to_srgb8([0.0, 0.0, 0.0, 0.0]), [0, 0, 0, 0]);
    assert_eq!(premul_linear_to_srgb8([1.0, 0.0, 0.0, 1.0]), [255, 0, 0, 255]);
    let half_grey = onepaint_color::srgb_to_linear(0.5);
    assert_eq!(premul_linear_to_srgb8([half_grey * 0.5, 0.0, 0.0, 0.5]), [128, 0, 0, 128]);
    let p = srgb8_to_premul_linear([128, 0, 0, 128]);
    assert!((p[3] - 128.0 / 255.0).abs() < 1e-6);
}

fn samples_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../happypaint/samples/examples")
}

#[test]
fn happypaint_samples_open_and_match_previews() {
    let dir = samples_dir();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        eprintln!("skipping: {} not found", dir.display());
        return;
    };
    let mut n = 0;
    for e in entries.flatten() {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) != Some("happypaint") {
            continue;
        }
        let doc = read_happypaint(&std::fs::read(&p).unwrap()).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        n += 1;
        // Animated docs preview a single frame; animation is not in slice 1.
        if doc.extra.get("animation").and_then(|a| a.get("enabled")).and_then(|v| v.as_bool()) == Some(true) {
            eprintln!("{}: animated, pixel check skipped", p.display());
            continue;
        }
        let preview = p.with_extension("preview.png");
        let Ok(pb) = std::fs::read(&preview) else {
            continue;
        };
        let (pw, ph, prgba) = decode_png_rgba8(&pb).unwrap();
        if (pw, ph) != (doc.width, doc.height) {
            continue;
        }
        // The previews come from happypaint's headless generator, which blends in
        // sRGB (gamma) space. Rebuild that composite from the decoded layers so the
        // check isolates decoding (layer order, placement, opacity, transfer curves).
        let (w, h) = (doc.width as i32, doc.height as i32);
        let mut acc = vec![[0.0f32; 4]; (w * h) as usize];
        for node in &doc.root {
            let Some(l) = node.as_layer() else { continue };
            if !l.visible {
                continue;
            }
            let px = l.pixels.read_rect(doc.bounds());
            for (i, p) in px.as_chunks::<4>().0.iter().enumerate() {
                let s = onepaint_color::prem_lin_to_srgb([p[0], p[1], p[2], p[3]]).map(|v| v * l.opacity);
                let k = 1.0 - s[3];
                let d = &mut acc[i];
                for c in 0..4 {
                    d[c] = s[c] + d[c] * k;
                }
            }
        }
        let mut err = 0.0f64;
        for (i, p) in acc.iter().enumerate() {
            for c in 0..3 {
                let ours = ((p[c] + 1.0 - p[3]).clamp(0.0, 1.0) * 255.0).round() as f64;
                err += (ours - prgba[i * 4 + c] as f64).abs();
            }
        }
        let mae = err / (acc.len() * 3) as f64;
        eprintln!("{}: mean abs error {mae:.3}/255", p.display());
        assert!(mae <= 2.0, "{}: mean abs error {mae}", p.display());
    }
    assert!(n > 0, "no samples read");
}

#[test]
fn impasto_height_round_trips_as_a_16_bit_png() {
    let doc = onepaint_raster::Rect::new(0, 0, 40, 30);
    let mut h = Surface::new();
    h.set(3, 4, [1.25; 4]);
    h.set(39, 29, [15.5; 4]);
    h.set(20, 10, [40.0; 4]); // over the store max: clamped to 16
    let png = encode_height_png(&h, doc).unwrap().unwrap();
    let back = decode_height_png(&png, doc).unwrap();
    for (x, y, v) in [(3, 4, 1.25), (39, 29, 15.5), (20, 10, 16.0), (0, 0, 0.0)] {
        assert!((back.get(x, y)[0] - v).abs() < 0.01, "({x},{y}): {:?}", back.get(x, y));
    }
    // happypaint's bytes: q = round(h/16·65535), R = high, G = low
    // (height-codec.ts; rounded since v0.241.34).
    let (_, _, rgba) = decode_png_rgba8(&png).unwrap();
    let i = (4 * 40 + 3) * 4;
    let q = ((rgba[i] as u32) << 8) | rgba[i + 1] as u32;
    assert_eq!(q, (1.25f64 / 16.0 * 65535.0).round() as u32);
    assert!(encode_height_png(&Surface::new(), doc).unwrap().is_none(), "flat fields are omitted");

    // Through the file: the layer gets its field back.
    let mut d = Document::new(40, 30, None);
    let mut l = Layer::new("Thick");
    l.height = Some(h);
    d.root.push(Node::Layer(l));
    let r = read_happypaint(&write_happypaint(&d, None, "test").unwrap()).unwrap();
    let got = r.root.iter().filter_map(|n| n.as_layer()).find(|l| l.name == "Thick").unwrap().height.as_ref().unwrap();
    assert!((got.get(3, 4)[0] - 1.25).abs() < 0.01);
}

#[test]
fn reads_count_progress_and_stop_when_cancelled() {
    let mut d = Document::new(600, 520, Some(Rgba::WHITE));
    let mut l = Layer::new("ink");
    fill(&mut l.pixels, 10, 10, 500, 400, [0.2, 0.1, 0.0, 0.5]);
    let mut m = Surface::new();
    fill(&mut m, 0, 0, 600, 520, [0.5, 0.5, 0.5, 1.0]);
    l.mask = Some(m);
    d.root.push(Node::Group(Group { children: vec![Node::Layer(l)], ..Group::new("g") }));
    let bytes = write_happypaint(&d, None, "t").unwrap();
    let p = Progress::default();
    let back = read_happypaint_with(&bytes, &p).unwrap();
    // Every tile and mask tile is counted, inside the group too.
    assert_eq!(p.fraction(), Some(1.0));
    assert_eq!(back.root.len(), d.root.len());
    let c = Progress::default();
    c.cancel();
    assert!(matches!(read_happypaint_with(&bytes, &c), Err(FormatError::Cancelled)));
    let flat = vec![1.0f32; 600 * 520 * 4];
    let psd = psd::write_psd(&d, &flat).unwrap();
    let p = Progress::default();
    psd::read_psd_with(&psd, &p).unwrap();
    assert_eq!(p.fraction(), Some(1.0));
    assert!(matches!(psd::read_psd_with(&psd, &c), Err(FormatError::Cancelled)));
}

#[test]
fn photoshop_modes_and_pass_through_survive_a_round_trip() {
    let mut d = Document::new(300, 200, Some(Rgba::WHITE));
    let mut g = Group::new("g");
    g.blend_mode = BlendMode::PassThrough;
    let mut l = Layer::new("ink");
    fill(&mut l.pixels, 10, 10, 50, 50, [0.2, 0.1, 0.0, 1.0]);
    l.blend_mode = BlendMode::VividLight;
    g.children.push(Node::Layer(l));
    let mut f = Layer::new("future");
    f.extra.insert(RAW_BLEND_KEY.into(), serde_json::json!("some-future-mode"));
    g.children.push(Node::Layer(f));
    d.root.push(Node::Group(g));
    let modes = |d: &Document| -> Vec<BlendMode> {
        let Node::Group(g) = d.root.last().unwrap() else { panic!("a group") };
        vec![g.blend_mode, g.children[0].blend_mode()]
    };
    let back = read_happypaint(&write_happypaint(&d, None, "t").unwrap()).unwrap();
    assert_eq!(modes(&back), [BlendMode::PassThrough, BlendMode::VividLight]);
    // A name onepaint doesn't know is kept and saved back.
    let Node::Group(g) = back.root.last().unwrap() else { panic!("a group") };
    let Node::Layer(f) = &g.children[1] else { panic!("a layer") };
    assert_eq!(f.extra.get(RAW_BLEND_KEY).and_then(|v| v.as_str()), Some("some-future-mode"));
    let flat = vec![1.0f32; 300 * 200 * 4];
    let psd = psd::read_psd(&psd::write_psd(&back, &flat).unwrap()).unwrap();
    assert_eq!(modes(&psd), [BlendMode::PassThrough, BlendMode::VividLight]);
}

/// A file around a hand-written manifest (no chunks unless given).
/// Where a file's manifest sits: after a 20-byte generation-12 header, or
/// the 12-byte legacy one.
pub fn manifest_range(u: &[u8]) -> std::ops::Range<usize> {
    let at = |i: usize| u32::from_le_bytes(u[i..i + 4].try_into().unwrap()) as usize;
    if u16::from_le_bytes([u[4], u[5]]) > VERSION_LEGACY { at(8)..at(8) + at(12) } else { 12..12 + at(8) }
}

pub fn manifest_of(u: &[u8]) -> serde_json::Value {
    serde_json::from_slice(&inflate_raw(&u[manifest_range(u)]).unwrap()).unwrap()
}

/// A generation-12 file around `manifest` (deflated here) and `chunks`.
pub fn seal(manifest: &serde_json::Value, chunks: &[u8]) -> Vec<u8> {
    seal_v12(FLAG_CHECKSUMS, &deflate_raw(&serde_json::to_vec(manifest).unwrap()), chunks)
}

fn file_with(manifest: &serde_json::Value, chunks: &[u8]) -> Vec<u8> {
    let z = deflate_raw(&serde_json::to_vec(manifest).unwrap());
    let mut f = header(9, 0, z.len() as u32).to_vec();
    f.extend_from_slice(&z);
    f.extend_from_slice(chunks);
    f
}

fn too_large(r: Result<Document, FormatError>) -> String {
    match r {
        Err(FormatError::TooLarge(m)) => m,
        other => panic!("expected TooLarge, got {:?}", other.map(|d| d.name)),
    }
}

// happypaint `storage/container-guard.ts` (review F10, v0.205.3).
#[test]
fn hostile_files_fail_with_a_message() {
    use serde_json::json;
    let doc = |w: u64, h: u64| json!({"id": "d", "name": "n", "width": w, "height": h});
    // An impossible canvas.
    let m = too_large(read_happypaint(&file_with(&json!({"doc": doc(1_000_000_000, 4), "nodes": []}), &[])));
    assert!(m.contains("canvas size"), "{m}");
    assert!(read_happypaint(&file_with(&json!({"doc": doc(0, 4), "nodes": []}), &[])).is_err());
    assert!(read_happypaint(&file_with(&json!({"doc": doc(limits::MAX_CANVAS_SIDE, 1), "nodes": []}), &[])).is_ok());

    // Groups nested past the depth budget.
    let mut n = json!({"id": "leaf", "name": "L"});
    for i in 0..limits::MAX_DEPTH {
        n = json!({"id": format!("g{i}"), "name": "G", "children": [n]});
    }
    let m = too_large(read_happypaint(&file_with(&json!({"doc": doc(4, 4), "nodes": [n]}), &[])));
    assert!(m.contains("too deeply"), "{m}");

    // Too many layers.
    let many: Vec<_> = (0..=limits::MAX_NODES).map(|i| json!({"id": format!("l{i}"), "name": "L"})).collect();
    let m = too_large(read_happypaint(&file_with(&json!({"doc": doc(4, 4), "nodes": many}), &[])));
    assert!(m.contains("too many layers"), "{m}");

    // Deflated data that unpacks past a budget stops there.
    let z = deflate_raw(&[b' '; 4096]);
    assert_eq!(inflate_raw_max(&z, 4096, "file").unwrap().len(), 4096);
    let m = match inflate_raw_max(&z, 4095, "file") {
        Err(FormatError::TooLarge(m)) => m,
        other => panic!("expected TooLarge, got {other:?}"),
    };
    assert!(m.contains("too large to open"), "{m}");

    // The recording reader uses the same budgets.
    let z = deflate_raw(&serde_json::to_vec(&json!({"doc": doc(1 << 20, 4), "nodes": []})).unwrap());
    let mut rec = b"HPRC".to_vec();
    rec.extend_from_slice(&[1, 0, 0, 0]);
    rec.extend_from_slice(&(z.len() as u32).to_le_bytes());
    rec.extend_from_slice(&z);
    assert!(matches!(happy_rec::read_happypaint_rec(&rec), Err(FormatError::TooLarge(_))));
}

// happypaint `storage/tile-decode.ts` (review F03, v0.205.2): one bad tile
// costs that tile, not the layer or the file.
#[test]
fn an_unreadable_tile_is_left_blank_and_its_layer_kept() {
    let mut d = Document::new_in(512, 256, None, Depth::Rgba8);
    d.root.clear();
    let mut ink = Layer::new("ink");
    // The two tiles differ, so their chunks aren't shared.
    fill(&mut ink.pixels, 0, 0, 256, 256, [0.5, 0.0, 0.0, 0.5]);
    fill(&mut ink.pixels, 256, 0, 256, 256, [0.0, 0.5, 0.0, 0.5]);
    let mut m = Surface::new();
    fill(&mut m, 0, 0, 256, 256, [0.2, 0.2, 0.2, 1.0]);
    fill(&mut m, 256, 0, 256, 256, [0.0, 0.0, 0.0, 1.0]);
    ink.mask = Some(m);
    d.root.push(Node::Layer(ink));
    d.root.push(Node::Layer(Layer::new("other")));
    let mut bytes = write_happypaint(&d, None, "t").unwrap();

    // Break the first colour tile's PNG (its IHDR) and the first mask tile's.
    let pngs: Vec<usize> = bytes.windows(8).enumerate().filter(|(_, w)| *w == b"\x89PNG\r\n\x1a\n").map(|(i, _)| i).collect();
    assert_eq!(pngs.len(), 4, "two colour tiles, two mask tiles");
    for &at in &[pngs[0], pngs[2]] {
        bytes[at + 16..at + 24].fill(0xff);
    }

    let p = Progress::default();
    let back = read_happypaint_with(&bytes, &p).unwrap();
    assert_eq!(p.damaged_layers(), vec!["ink".to_string()]);
    assert_eq!(back.root.len(), 2, "the layer is kept");
    let Node::Layer(l) = &back.root[0] else { panic!() };
    assert_eq!(l.pixels.get(10, 10)[3], 0.0, "the broken tile is blank");
    assert!(l.pixels.get(300, 10)[3] > 0.4, "the other tile is intact");
    let m = l.mask.as_ref().unwrap();
    assert_eq!(m.get(10, 10)[0], 1.0, "a broken mask tile reveals");
    assert_eq!(m.get(300, 10)[0], 0.0, "the other mask tile is intact");
    assert_eq!(p.fraction(), Some(1.0), "every tile still counts");

    // A clean file notes nothing.
    let p = Progress::default();
    read_happypaint_with(&write_happypaint(&d, None, "t").unwrap(), &p).unwrap();
    assert!(p.damaged_layers().is_empty());
}

// happypaint v0.207.0 (review F07): float drawings keep their exact samples.
#[test]
fn float_drawings_round_trip_exactly_as_v10() {
    for (depth, fmt) in [(Depth::Rgba16F, "f16"), (Depth::Rgba32F, "f32")] {
        let mut d = Document::new_in(300, 40, None, depth);
        d.root.clear();
        let mut l = Layer::new("hdr");
        // Nearby values 8 bits merged, and one brighter than white.
        fill(&mut l.pixels, 0, 0, 2, 1, [0.5, 0.5, 0.5, 1.0]);
        fill(&mut l.pixels, 2, 0, 2, 1, [0.501, 0.501, 0.501, 1.0]);
        fill(&mut l.pixels, 260, 10, 4, 4, [3.0, 1.5, 0.25, 1.0]);
        // Off-canvas pixels keep theirs too.
        fill(&mut l.pixels, -6, 5, 4, 2, [2.0, 0.0, 0.0, 1.0]);
        let mut m = Surface::new();
        fill(&mut m, 0, 0, 300, 40, [0.5, 0.5, 0.5, 1.0]);
        l.mask = Some(m);
        d.root.push(Node::Layer(l));
        let bytes = write_happypaint(&d, None, "t").unwrap();
        assert_eq!(u16::from_le_bytes([bytes[4], bytes[5]]), VERSION);
        let manifest: serde_json::Value = manifest_of(&bytes);
        let node = &manifest["nodes"][0];
        assert!(node["tiles"].as_array().unwrap().iter().all(|t| t["fmt"] == fmt), "{depth:?}");
        assert!(node["maskTiles"].as_array().unwrap().iter().all(|t| t.get("fmt").is_none()), "masks stay PNG");
        assert_eq!(node["overflow"]["fmt"], fmt);

        let back = read_happypaint(&bytes).unwrap();
        assert_eq!(back.depth, depth);
        let (Node::Layer(a), Node::Layer(b)) = (&d.root[0], &back.root[0]) else { panic!() };
        for (x, y) in [(0, 0), (2, 0), (261, 11), (-5, 5), (100, 20)] {
            assert_eq!(a.pixels.get(x, y), b.pixels.get(x, y), "{depth:?} at {x},{y}");
        }
        assert_ne!(b.pixels.get(0, 0), b.pixels.get(2, 0), "0.5 and 0.501 stay apart (one byte in 8 bits)");
        assert_eq!(b.pixels.get(261, 11)[0], 3.0, "brighter than white survives");
        assert!((b.mask.as_ref().unwrap().get(5, 5)[0] - 0.5).abs() < 1.0 / 255.0);
    }

    // Every file is generation 12, float or not.
    let d = Document::new_in(64, 64, Some(Rgba::WHITE), Depth::Rgba8);
    let bytes = write_happypaint(&d, None, "t").unwrap();
    assert_eq!(u16::from_le_bytes([bytes[4], bytes[5]]), VERSION);
}

#[test]
fn unknown_or_broken_float_tiles() {
    use serde_json::json;
    let tile = encode_float_tile(&[0.75f32; 4 * 4], 2, 2, FloatFormat::F16).unwrap();
    let node =
        |fmt: &str, len: usize| json!({"id": "l", "name": "L", "tiles": [{"key": 0, "fmt": fmt, "chunk": {"offset": 0, "len": len}}]});
    let doc = json!({"id": "d", "name": "n", "width": 2, "height": 2, "depth": "16-bit-float"});

    let ok = read_happypaint(&file_with(&json!({"doc": doc, "nodes": [node("f16", tile.len())]}), &tile)).unwrap();
    let Node::Layer(l) = &ok.root[0] else { panic!() };
    assert_eq!(l.pixels.get(1, 1), [0.75; 4]);

    // An unknown format is a broken file, as in happypaint.
    assert!(matches!(
        read_happypaint(&file_with(&json!({"doc": doc, "nodes": [node("f64", tile.len())]}), &tile)),
        Err(FormatError::Corrupt(_))
    ));

    // A float tile that won't decode costs that tile only.
    let mut broken = tile.clone();
    broken[4] = 7;
    let p = Progress::default();
    let back = read_happypaint_with(&file_with(&json!({"doc": doc, "nodes": [node("f16", broken.len())]}), &broken), &p).unwrap();
    assert_eq!(p.damaged_layers(), vec!["L".to_string()]);
    let Node::Layer(l) = &back.root[0] else { panic!() };
    assert!(l.pixels.tile(0, 0).is_none());
}

// happypaint v0.208.0 (review F14): relief is stored as 256² tiles, only
// where there is any; the full-canvas `height` PNG is still read.
#[test]
fn impasto_relief_is_written_as_tiles_v11() {
    use serde_json::json;
    let mut d = Document::new_in(600, 300, None, Depth::Rgba8);
    d.root.clear();
    let mut h = Surface::new();
    h.set(10, 10, [2.0; 4]);
    h.set(520, 280, [7.5; 4]);
    let mut l = Layer::new("Thick");
    l.height = Some(h.clone());
    d.root.push(Node::Layer(l));
    let bytes = write_happypaint(&d, None, "t").unwrap();
    assert_eq!(u16::from_le_bytes([bytes[4], bytes[5]]), VERSION);
    let manifest = manifest_of(&bytes);
    let node = &manifest["nodes"][0];
    assert!(node.get("height").is_none());
    let keys: Vec<u64> = node["heightTiles"].as_array().unwrap().iter().map(|t| t["key"].as_u64().unwrap()).collect();
    assert_eq!(keys.len(), 2, "only the two tiles with relief: {keys:?}");

    let back = read_happypaint(&bytes).unwrap();
    let got = back.root[0].as_layer().unwrap().height.as_ref().unwrap();
    for (x, y, v) in [(10, 10, 2.0), (520, 280, 7.5), (300, 100, 0.0)] {
        assert!((got.get(x, y)[0] - v).abs() < 0.01, "({x},{y})");
    }
    assert!(back.root[0].as_layer().unwrap().extra.get("heightTiles").is_none(), "not kept as an extra too");

    // An older file's full-canvas PNG reads into the same field.
    let png = encode_height_png(&h, onepaint_raster::Rect::new(0, 0, 600, 300)).unwrap().unwrap();
    let doc = json!({"id": "d", "name": "n", "width": 600, "height": 300});
    let old = file_with(&json!({"doc": doc, "nodes": [{"id": "l", "name": "Thick", "height": {"offset": 0, "len": png.len()}}]}), &png);
    let back = read_happypaint(&old).unwrap();
    assert!((back.root[0].as_layer().unwrap().height.as_ref().unwrap().get(520, 280)[0] - 7.5).abs() < 0.01);

    // A relief tile that won't decode stays flat; the rest come back.
    let good = encode_height_png(&h, onepaint_raster::Rect::new(0, 0, 256, 256)).unwrap().unwrap();
    let bad = vec![0u8; 20];
    let mut chunks = good.clone();
    chunks.extend_from_slice(&bad);
    let tiles = json!([
        {"key": 0, "chunk": {"offset": 0, "len": good.len()}},
        {"key": 2 << 16, "chunk": {"offset": good.len(), "len": bad.len()}}
    ]);
    let p = Progress::default();
    let back =
        read_happypaint_with(&file_with(&json!({"doc": doc, "nodes": [{"id": "l", "name": "Thick", "heightTiles": tiles}]}), &chunks), &p)
            .unwrap();
    assert_eq!(p.damaged_layers(), vec!["Thick".to_string()]);
    assert!((back.root[0].as_layer().unwrap().height.as_ref().unwrap().get(10, 10)[0] - 2.0).abs() < 0.01);
}

// Autosave re-encodes only changed tiles (happypaint v0.205.0 reads back only
// what changed): a cached write must equal a fresh one, byte for byte.
#[test]
fn cached_writes_match_fresh_ones_and_pick_up_changes() {
    for depth in [Depth::Rgba8, Depth::Rgba16F] {
        let mut d = Document::new_in(600, 300, Some(Rgba::WHITE), depth);
        let Node::Layer(l) = d.root.last_mut().unwrap() else { panic!() };
        fill(&mut l.pixels, 10, 10, 500, 200, [0.3, 0.1, 0.0, 0.6]);
        l.mask = Some(Surface::new());
        let mut h = Surface::new();
        h.set(20, 20, [3.0; 4]);
        l.height = Some(h);
        let mut cache = ChunkCache::default();
        let first = write_happypaint_cached(&d, None, "t", &mut cache).unwrap();
        assert_eq!(first, write_happypaint(&d, None, "t").unwrap());
        assert!(!cache.is_empty());

        // One tile changes; the rest come from the cache.
        let Node::Layer(l) = d.root.last_mut().unwrap() else { panic!() };
        l.pixels.set(300, 100, [0.0, 0.0, 0.9, 1.0]);
        let second = write_happypaint_cached(&d, None, "t", &mut cache).unwrap();
        assert_eq!(second, write_happypaint(&d, None, "t").unwrap(), "{depth:?}");
        let back = read_happypaint(&second).unwrap();
        let Node::Layer(b) = back.root.last().unwrap() else { panic!() };
        assert!(b.pixels.get(300, 100)[2] > 0.8, "the changed tile was re-encoded");

        // A layer that's gone leaves the cache.
        let n = cache.len();
        d.root.pop();
        write_happypaint_cached(&d, None, "t", &mut cache).unwrap();
        assert!(cache.len() < n);
    }
}

// happypaint v0.211.4 (header flags, chunk checksums) and v0.241.22
// (generation 12: header CRC, `requires`, cut-short salvage).
mod checksums {
    use super::*;
    use serde_json::json;

    fn two_tiles() -> (Document, Vec<u8>) {
        let mut d = Document::new_in(512, 256, None, Depth::Rgba8);
        d.root.clear();
        let mut ink = Layer::new("ink");
        fill(&mut ink.pixels, 0, 0, 256, 256, [0.5, 0.0, 0.0, 0.5]);
        fill(&mut ink.pixels, 256, 0, 256, 256, [0.0, 0.5, 0.0, 0.5]);
        d.root.push(Node::Layer(ink));
        let bytes = write_happypaint(&d, Some(b"thumb-bytes"), "t").unwrap();
        (d, bytes)
    }

    /// Where a chunk's bytes start in the file.
    fn chunk_at(u: &[u8], r: &serde_json::Value) -> usize {
        manifest_range(u).end + r["offset"].as_u64().unwrap() as usize
    }

    fn manifest(u: &[u8]) -> serde_json::Value {
        manifest_of(u)
    }

    /// `u` with its header CRC recomputed (after editing header bytes).
    fn reseal(mut u: Vec<u8>) -> Vec<u8> {
        let r = manifest_range(&u);
        let c = container::head_crc(&u[..r.start], &u[r.clone()]);
        u[16..20].copy_from_slice(&c.to_le_bytes());
        u
    }

    fn refused(u: &[u8]) -> String {
        match read_happypaint(u) {
            Err(e) => e.to_string(),
            Ok(_) => panic!("expected a refusal"),
        }
    }

    fn one_layer(nodes: serde_json::Value) -> serde_json::Value {
        json!({"app": "0.241.30", "doc": {"id": "d", "name": "n", "width": 8, "height": 8}, "nodes": nodes})
    }

    #[test]
    fn a_new_file_is_generation_12_with_a_header_crc_and_no_trailer() {
        let (_, u) = two_tiles();
        assert_eq!(u16::from_le_bytes([u[4], u[5]]), VERSION);
        assert_eq!(VERSION, 12);
        assert_eq!(u16::from_le_bytes([u[6], u[7]]) & FLAG_CHECKSUMS, FLAG_CHECKSUMS);
        assert_eq!(u32::from_le_bytes(u[8..12].try_into().unwrap()) as usize, HEAD_BYTES_V12);
        assert!(manifest_range(&u).end < u.len());
        assert_ne!(&u[u.len() - 8..u.len() - 4], b"HPCK");
        let m = manifest(&u);
        assert!(m["nodes"][0]["tiles"][0]["chunk"]["crc"].is_u64());
        assert_eq!(m["doc"]["pixels"], container::pixel_conventions());
        assert!(m.get("requires").is_none() && m.get("minApp").is_none());
        assert_eq!(m["app"], "onepaint t");
    }

    #[test]
    fn a_corrupt_tile_costs_only_that_tile() {
        let (_, mut u) = two_tiles();
        let m = manifest(&u);
        // A byte deep in the second tile's chunk, past its PNG header: only
        // the checksum can tell.
        let r = &m["nodes"][0]["tiles"][1]["chunk"];
        let at = chunk_at(&u, r) + r["len"].as_u64().unwrap() as usize - 20;
        u[at] ^= 0xff;
        let p = Progress::default();
        let back = read_happypaint_with(&u, &p).unwrap();
        let Node::Layer(l) = &back.root[0] else { panic!() };
        assert!(l.pixels.get(10, 10)[3] > 0.4, "the first tile is intact");
        assert_eq!(l.pixels.get(300, 10)[3], 0.0, "the corrupt one is blank");
        assert_eq!(p.damaged_layers(), vec!["ink".to_string()]);
    }

    #[test]
    fn a_corrupt_thumbnail_reads_as_none() {
        let (_, mut u) = two_tiles();
        assert_eq!(read_thumbnail(&u).unwrap().as_deref(), Some(&b"thumb-bytes"[..]));
        let at = chunk_at(&u, &manifest(&u)["thumbnail"]);
        u[at] ^= 1;
        assert_eq!(read_thumbnail(&u).unwrap(), None);
    }

    #[test]
    fn a_corrupt_manifest_or_header_is_refused() {
        let (_, u) = two_tiles();
        let mut bad = u.clone();
        bad[22] ^= 1;
        assert!(refused(&bad).contains("checksum"));
        let mut bad = u.clone();
        bad[6] ^= 0x80;
        assert!(refused(&bad).contains("checksum"), "the header CRC covers the flags");
        let mut bad = u.clone();
        bad[8..12].copy_from_slice(&10u32.to_le_bytes());
        assert!(refused(&bad).contains("header is unreadable"));
    }

    #[test]
    fn a_file_cut_short_keeps_what_came_before_the_cut() {
        let (_, u) = two_tiles();
        let r = &manifest(&u)["nodes"][0]["tiles"][1]["chunk"];
        let cut = &u[..chunk_at(&u, r) + 4];
        let p = Progress::default();
        let back = read_happypaint_with(cut, &p).unwrap();
        let l = back.root[0].as_layer().unwrap();
        assert!(l.pixels.get(10, 10)[3] > 0.4, "tile one is intact");
        assert_eq!(l.pixels.get(300, 10)[3], 0.0, "tile two is blank");
        assert_eq!(p.damaged_layers(), vec!["ink".to_string()]);
    }

    #[test]
    fn an_unknown_required_flag_is_refused_an_optional_one_ignored() {
        let (_, u) = two_tiles();
        let with = |flags: u16| {
            let mut u = u.clone();
            u[6..8].copy_from_slice(&flags.to_le_bytes());
            reseal(u)
        };
        assert!(refused(&with(FLAG_CHECKSUMS | 0x0100)).contains("newer version"));
        let back = read_happypaint(&with(FLAG_CHECKSUMS | 0x0080)).unwrap();
        assert!(back.root[0].as_layer().unwrap().pixels.get(10, 10)[3] > 0.4);
    }

    #[test]
    fn later_header_fields_are_skipped_and_covered_by_the_crc() {
        let (_, u) = two_tiles();
        let mut v = u[..20].to_vec();
        v[8..12].copy_from_slice(&28u32.to_le_bytes());
        v.extend_from_slice(&[7; 8]);
        v.extend_from_slice(&u[20..]);
        let v = reseal(v);
        assert!(read_happypaint(&v).unwrap().root[0].as_layer().unwrap().pixels.get(10, 10)[3] > 0.4);
        let mut w = v.clone();
        w[24] ^= 1;
        assert!(refused(&w).contains("checksum"));
    }

    #[test]
    fn a_later_generation_is_refused_naming_it() {
        let (_, mut u) = two_tiles();
        u[4] = 13;
        let e = refused(&u);
        assert!(e.contains("file format 13") && e.contains("Update onepaint"), "{e}");
    }

    #[test]
    fn requires_names_what_this_version_cannot_read() {
        let mut m = one_layer(json!([]));
        m["requires"] = json!(["audio-tracks"]);
        m["minApp"] = json!("1.3.0");
        let e = refused(&seal(&m, &[]));
        assert!(e.contains("audio-tracks") && e.contains("1.3.0 or later"), "{e}");
        m["requires"] = json!([]);
        assert!(read_happypaint(&seal(&m, &[])).is_ok());
        m["requires"] = json!(["overflow-tiles", "psd-compact"]);
        assert!(read_happypaint(&seal(&m, &[])).is_ok());
        m["requires"] = json!("x");
        assert!(refused(&seal(&m, &[])).contains("feature list is unreadable"));
    }

    #[test]
    fn pixel_conventions_colour_space_and_depth_are_checked() {
        for (k, v) in [("tileSize", json!(512)), ("png", json!("premultiplied")), ("float", json!("straight")), ("reliefRange", json!(32))]
        {
            let mut m = one_layer(json!([]));
            m["doc"]["pixels"] = container::pixel_conventions();
            m["doc"]["pixels"][k] = v;
            assert!(refused(&seal(&m, &[])).contains("layout this version"), "{k}");
        }
        let mut m = one_layer(json!([]));
        m["doc"]["colorSpace"] = json!("rec2020");
        assert!(refused(&seal(&m, &[])).contains("colour space"));
        let mut m = one_layer(json!([]));
        m["doc"]["depth"] = json!("64-bit-float");
        assert!(refused(&seal(&m, &[])).contains("colour depth"));
        let mut m = one_layer(json!([]));
        m["doc"]["colorSpace"] = json!("display-p3");
        m["doc"]["depth"] = json!("16-bit-float");
        m["doc"]["pixels"] = json!({"tileSize": 256, "later": true});
        let d = read_happypaint(&seal(&m, &[])).unwrap();
        assert!(!d.extra.contains_key("pixels"), "written fresh on save, never kept");
    }

    #[test]
    fn a_ref_that_is_not_a_place_in_the_file_is_refused() {
        let m = one_layer(json!([{"id": "l", "name": "L", "tiles": [{"key": 0, "chunk": {"offset": -4, "len": 4}}]}]));
        assert!(refused(&seal(&m, &[0; 8])).contains("outside the file"));
        // Past the end is a cut-short file: the layer stays, blank.
        let m = one_layer(json!([{"id": "l", "name": "L", "tiles": [{"key": 0, "chunk": {"offset": 0, "len": 999}}]}]));
        let d = read_happypaint(&seal(&m, &[0; 10])).unwrap();
        assert_eq!(d.root[0].as_layer().unwrap().pixels.get(1, 1)[3], 0.0);
    }

    #[test]
    fn a_resave_round_trips() {
        let (_, u) = two_tiles();
        let back = read_happypaint(&u).unwrap();
        let again = write_happypaint(&back, None, "t").unwrap();
        let back2 = read_happypaint(&again).unwrap();
        let (a, b) = (back.root[0].as_layer().unwrap(), back2.root[0].as_layer().unwrap());
        assert_eq!(a.pixels.get(300, 10), b.pixels.get(300, 10));
    }

    // ── Generation 11 still opens ──

    /// A generation-11 file as happypaint v0.241.21 wrote it: 12-byte header,
    /// chunk CRCs, the HPCK trailer.
    fn gen11() -> Vec<u8> {
        let (_, u) = two_tiles();
        let mut m = manifest(&u);
        m["app"] = json!("0.241.21");
        let chunks = &u[manifest_range(&u).end..];
        let z = deflate_raw(&serde_json::to_vec(&m).unwrap());
        let mut f = header(11, FLAG_CHECKSUMS, z.len() as u32).to_vec();
        f.extend_from_slice(&z);
        let c = crc32(&f);
        f.extend_from_slice(chunks);
        f.extend_from_slice(b"HPCK");
        f.extend_from_slice(&c.to_le_bytes());
        f
    }

    #[test]
    fn generation_11_opens_salvages_and_resaves_as_12() {
        let f = gen11();
        let d = read_happypaint(&f).unwrap();
        assert!(d.root[0].as_layer().unwrap().pixels.get(300, 10)[3] > 0.4);
        let mut bad = f.clone();
        bad[14] ^= 1;
        assert!(refused(&bad).contains("checksum"));
        // Cut inside tile two: the trailer is gone, the manifest is read
        // unverified, and the chunks answer to their own CRCs.
        let m = manifest(&f);
        let r = &m["nodes"][0]["tiles"][1]["chunk"];
        let cut = &f[..chunk_at(&f, r) + 6];
        let d = read_happypaint(cut).unwrap();
        let l = d.root[0].as_layer().unwrap();
        assert!(l.pixels.get(10, 10)[3] > 0.4 && l.pixels.get(300, 10)[3] == 0.0);
        let again = write_happypaint(&read_happypaint(&f).unwrap(), None, "t").unwrap();
        assert_eq!(u16::from_le_bytes([again[4], again[5]]), 12);
    }

    #[test]
    fn version_9_without_checksums_opens() {
        let (_, u) = two_tiles();
        let mut m = manifest(&u);
        for t in m["nodes"][0]["tiles"].as_array_mut().unwrap() {
            t["chunk"].as_object_mut().unwrap().remove("crc");
        }
        let z = deflate_raw(&serde_json::to_vec(&m).unwrap());
        let mut f = header(9, 0, z.len() as u32).to_vec();
        f.extend_from_slice(&z);
        f.extend_from_slice(&u[manifest_range(&u).end..]);
        assert!(read_happypaint(&f).unwrap().root[0].as_layer().unwrap().pixels.get(300, 10)[3] > 0.4);
    }
}

// happypaint v0.241.23: who saved a file.
mod written_by {
    use super::*;

    #[test]
    fn versions_parse_and_compare_as_numbers() {
        assert_eq!(parse_version("0.241.22"), Some([0, 241, 22]));
        for v in ["dev", "", "1.0", "1.0.0-beta", "1.2.3.4", "a.b.c"] {
            assert_eq!(parse_version(v), None, "{v}");
        }
        assert!(is_newer_version("0.241.100", "0.241.99"));
        assert!(is_newer_version("0.242.0", "0.241.99"));
        assert!(is_newer_version("1.0.0", "0.999.999"));
        assert!(!is_newer_version("0.241.22", "0.241.22"));
        assert!(!is_newer_version("dev", "0.1.0") && !is_newer_version("0.2.0", "dev"));
    }

    #[test]
    fn a_later_onepaint_file_is_refused_a_happypaint_one_is_not() {
        let d = Document::new(8, 8, None);
        let later = write_happypaint(&d, None, "0.3.0").unwrap();
        match read_happypaint_as(&later, &Progress::default(), Some("0.2.9")) {
            Err(e @ FormatError::Newer { .. }) => {
                let m = e.to_string();
                assert!(m.contains("newer version of onepaint (v0.3.0)") && m.contains("Update onepaint"), "{m}");
            }
            other => panic!("expected Newer, got {:?}", other.map(|d| d.name)),
        }
        assert!(read_happypaint_as(&later, &Progress::default(), Some("0.3.0")).is_ok());
        assert!(read_happypaint_as(&later, &Progress::default(), Some("0.3.1")).is_ok());
        // happypaint stamps a bare version; onepaint's own number says
        // nothing about it.
        let mut m = manifest_of(&later);
        m["app"] = serde_json::json!("0.241.32");
        let hp = seal(&m, &[]);
        let d = read_happypaint_as(&hp, &Progress::default(), Some("0.1.0")).unwrap();
        assert_eq!(HappySource::of(&d).unwrap().written_by.as_deref(), Some("0.241.32"));
    }
}

// happypaint v0.241.28: the full-size picture.
mod saved_picture {
    use super::*;
    use serde_json::json;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\x01\x02\x03\x04\x05\x06\x07\x08";

    fn drawing() -> Document {
        let mut d = Document::new(64, 48, None);
        d.name = "Walk cycle".into();
        d
    }

    fn with_picture() -> Vec<u8> {
        let mut c = ChunkCache::default();
        write_happypaint_parts(
            &drawing(),
            &SaveParts { thumbnail_jpeg: Some(b"jpg"), composite_png: Some(PNG), ..Default::default() },
            "t",
            &mut c,
        )
        .unwrap()
    }

    #[test]
    fn the_picture_is_written_after_the_thumbnail() {
        let u = with_picture();
        let m = manifest_of(&u);
        let c = &m["composite"];
        assert_eq!((c["type"].as_str(), c["width"].as_u64(), c["height"].as_u64()), (Some("image/png"), Some(64), Some(48)));
        assert_eq!(c["chunk"]["len"].as_u64(), Some(16));
        assert!(c["chunk"]["crc"].is_u64() && m.get("requires").is_none());
        assert_eq!(m["thumbnail"]["offset"].as_u64(), Some(0));
        let p = read_saved_picture(&u).unwrap();
        assert_eq!((p.png.as_slice(), p.width, p.height, p.name.as_deref()), (PNG, 64, 48, Some("Walk cycle")));
        assert!(read_happypaint(&u).is_ok());
    }

    #[test]
    fn no_picture_none_given() {
        let u = write_happypaint(&drawing(), None, "t").unwrap();
        assert!(manifest_of(&u).get("composite").is_none());
        assert_eq!(read_saved_picture(&u), None);
    }

    #[test]
    fn a_damaged_or_malformed_picture_is_ignored() {
        let mut u = with_picture();
        let m = manifest_of(&u);
        let at = manifest_range(&u).end + m["composite"]["chunk"]["offset"].as_u64().unwrap() as usize + 9;
        u[at] ^= 1;
        assert_eq!(read_saved_picture(&u), None);
        assert!(read_happypaint(&u).is_ok(), "the drawing still opens");
        let u = with_picture();
        let chunks = u[manifest_range(&u).end..].to_vec();
        for bad in [
            json!({"type": "image/webp", "width": 64, "height": 48, "chunk": m["composite"]["chunk"]}),
            json!({"type": "image/png", "width": 0, "height": 48, "chunk": m["composite"]["chunk"]}),
            json!({"type": "image/png", "width": 64, "height": 48, "chunk": {"offset": -1, "len": 16}}),
            json!("x"),
        ] {
            let mut m = m.clone();
            m["composite"] = bad;
            let f = seal(&m, &chunks);
            assert_eq!(read_saved_picture(&f), None);
            assert!(read_happypaint(&f).is_ok());
        }
    }

    #[test]
    fn files_this_version_refuses_still_show_their_picture() {
        let u = with_picture();
        let m = manifest_of(&u);
        let chunks = u[manifest_range(&u).end..].to_vec();
        let mut later = u.clone();
        later[4] = 13;
        let mut needs = m.clone();
        needs["requires"] = json!(["audio-tracks"]);
        let mut tiles = m.clone();
        tiles["doc"]["pixels"]["tileSize"] = json!(512);
        let mut bad_crc = u.clone();
        bad_crc[16] ^= 1;
        for f in [later, seal(&needs, &chunks), seal(&tiles, &chunks), bad_crc] {
            assert!(read_happypaint(&f).is_err());
            let p = read_saved_picture(&f).unwrap();
            assert_eq!((p.width, p.height, p.name.as_deref(), p.png.as_slice()), (64, 48, Some("Walk cycle"), PNG));
        }
    }

    #[test]
    fn no_picture_from_anything_else() {
        let u = with_picture();
        let mut m = manifest_of(&u);
        let chunks = u[manifest_range(&u).end..].to_vec();
        let mut sig = chunks.clone();
        let off = m["composite"]["chunk"]["offset"].as_u64().unwrap() as usize;
        sig[off] = 0;
        m["composite"]["chunk"].as_object_mut().unwrap().remove("crc");
        assert_eq!(read_saved_picture(&seal(&m, &sig)), None, "wrong signature");
        let mut past = m.clone();
        past["composite"]["chunk"]["offset"] = json!(10_000);
        assert_eq!(read_saved_picture(&seal(&past, &chunks)), None, "past the end");
        let z = deflate_raw(&serde_json::to_vec(&manifest_of(&u)).unwrap());
        let mut g11 = header(11, 0, z.len() as u32).to_vec();
        g11.extend_from_slice(&z);
        g11.extend_from_slice(&chunks);
        assert_eq!(read_saved_picture(&g11), None, "generation 11");
        assert_eq!(read_saved_picture(b"not a drawing at all"), None);
        assert_eq!(read_saved_picture(&[]), None);
    }
}

// happypaint v0.241.29: off-canvas pixels as signed-grid tiles.
mod overflow_tiles {
    use super::*;
    use serde_json::json;

    #[test]
    fn negative_tiles_round_trip_and_require_the_feature() {
        let mut d = Document::new_in(300, 200, None, Depth::Rgba8);
        d.root.clear();
        let mut l = Layer::new("ink");
        // (-700, -40) 600 × 300: tiles (-3..=-1, -1..=1), as happypaint's fixture.
        fill(&mut l.pixels, -700, -40, 1, 1, [1.0, 0.0, 0.0, 1.0]);
        fill(&mut l.pixels, -101, 259, 1, 1, [0.0, 1.0, 0.0, 1.0]);
        fill(&mut l.pixels, 10, 10, 5, 5, [0.0, 0.0, 1.0, 1.0]);
        d.root.push(Node::Layer(l));
        let u = write_happypaint(&d, None, "t").unwrap();
        let m = manifest_of(&u);
        assert_eq!(m["requires"], json!(["overflow-tiles"]));
        assert_eq!(m["minApp"], json!("0.241.29"));
        let ov = &m["nodes"][0]["overflow"];
        assert!(ov.get("chunk").is_none());
        assert_eq!(ov["rect"], json!({"x": -700, "y": -40, "width": 600, "height": 300}));
        let at: Vec<(i64, i64)> =
            ov["tiles"].as_array().unwrap().iter().map(|t| (t["x"].as_i64().unwrap(), t["y"].as_i64().unwrap())).collect();
        assert_eq!(at, vec![(-3, -1), (-1, 1)], "ty-major, transparent tiles left out");
        let back = read_happypaint(&u).unwrap();
        let px = &back.root[0].as_layer().unwrap().pixels;
        assert!(px.get(-700, -40)[0] > 0.99 && px.get(-101, 259)[1] > 0.99 && px.get(12, 12)[2] > 0.99);
        assert_eq!(px.get(-699, -40)[3], 0.0);
    }

    #[test]
    fn float_overflow_tiles_keep_exact_samples() {
        let mut d = Document::new_in(100, 100, None, Depth::Rgba32F);
        d.root.clear();
        let mut l = Layer::new("hdr");
        fill(&mut l.pixels, -5, 3, 2, 2, [3.0, 0.25, 0.0, 1.0]);
        fill(&mut l.pixels, 120, 3, 2, 2, [0.125, 0.0, 0.0, 0.5]);
        d.root.push(Node::Layer(l));
        let u = write_happypaint(&d, None, "t").unwrap();
        let ov = &manifest_of(&u)["nodes"][0]["overflow"];
        assert_eq!(ov["fmt"], "f32");
        let back = read_happypaint(&u).unwrap();
        let px = &back.root[0].as_layer().unwrap().pixels;
        assert_eq!(px.get(-5, 3), [3.0, 0.25, 0.0, 1.0]);
        assert_eq!(px.get(121, 4), [0.125, 0.0, 0.0, 0.5]);
    }

    #[test]
    fn bad_indices_and_damaged_tiles_cost_only_themselves() {
        let mut d = Document::new_in(100, 100, None, Depth::Rgba8);
        d.root.clear();
        let mut l = Layer::new("ink");
        fill(&mut l.pixels, -10, 10, 2, 2, [1.0, 0.0, 0.0, 1.0]);
        fill(&mut l.pixels, 300, 10, 2, 2, [0.0, 1.0, 0.0, 1.0]);
        d.root.push(Node::Layer(l));
        let u = write_happypaint(&d, None, "t").unwrap();
        let chunks = u[manifest_range(&u).end..].to_vec();
        let m = manifest_of(&u);
        let tiles = m["nodes"][0]["overflow"]["tiles"].clone();
        assert_eq!(tiles.as_array().unwrap().len(), 2);
        for (i, bad) in
            [json!({"x": 0.5}), json!({"x": 1_000_000_000i64}), json!({"chunk": {"offset": 1_000_000, "len": 9}})].into_iter().enumerate()
        {
            let mut m = m.clone();
            for (k, v) in bad.as_object().unwrap() {
                m["nodes"][0]["overflow"]["tiles"][0][k] = v.clone();
            }
            let p = Progress::default();
            let back = read_happypaint_with(&seal(&m, &chunks), &p).unwrap();
            let px = &back.root[0].as_layer().unwrap().pixels;
            assert_eq!(px.get(-10, 10)[3], 0.0, "case {i}: the bad tile is lost");
            assert!(px.get(300, 10)[1] > 0.99, "case {i}: its neighbour is intact");
        }
        let mut m = m.clone();
        let c = m["nodes"][0]["overflow"]["tiles"][0]["chunk"]["crc"].as_u64().unwrap();
        m["nodes"][0]["overflow"]["tiles"][0]["chunk"]["crc"] = json!(c ^ 1);
        let p = Progress::default();
        let back = read_happypaint_with(&seal(&m, &chunks), &p).unwrap();
        assert_eq!(back.root[0].as_layer().unwrap().pixels.get(-10, 10)[3], 0.0);
        assert_eq!(p.damaged_layers(), vec!["ink".to_string()]);
    }

    #[test]
    fn the_single_image_form_still_reads() {
        // Written by happypaint up to v0.241.28: one PNG of the whole rect.
        let mut rgba = vec![0u8; 4 * 3 * 2];
        rgba[..4].copy_from_slice(&[255, 0, 0, 255]);
        let png = encode_png_rgba8(3, 2, &rgba).unwrap();
        let m = json!({"app": "0.241.28", "doc": {"id": "d", "name": "n", "width": 8, "height": 8, "depth": "8-bit"},
            "nodes": [{"id": "l", "name": "L", "tiles": [],
                "overflow": {"rect": {"x": -3, "y": 0, "width": 3, "height": 2}, "chunk": {"offset": 0, "len": png.len()}}}]});
        let d = read_happypaint(&seal(&m, &png)).unwrap();
        assert!(d.root[0].as_layer().unwrap().pixels.get(-3, 0)[0] > 0.99);
    }
}

// happypaint v0.241.24–27: Photoshop records and assets kept byte-exact.
mod kept_chunks {
    use super::*;
    use serde_json::json;

    fn file() -> Vec<u8> {
        let rec = b"psd-record-bytes";
        let shell = b"psd-shell";
        let tip = [7u8; 16 * 16];
        let font = b"OTTO-font-bytes";
        let mut chunks = Vec::new();
        let mut at = |b: &[u8]| {
            let r = json!({"offset": chunks.len(), "len": b.len(), "crc": crc32(b)});
            chunks.extend_from_slice(b);
            r
        };
        let (rec_r, shell_r, tip_r, font_r) = (at(rec), at(shell), at(&tip), at(font));
        let sha = "ab".repeat(32);
        let m = json!({
            "app": "0.241.27", "requires": ["psd-compact"], "minApp": "0.241.24",
            "doc": {"id": "d", "name": "n", "width": 8, "height": 8, "depth": "8-bit",
                "psd": {"chunk": shell_r, "layersIn": "main", "compact": true},
                "fontLinks": [{"family": "Lobster", "label": "Lobster", "url": "https://fonts.googleapis.com/css2?family=Lobster"}],
                "assets": [
                    {"kind": "tip", "id": "custom:t1", "chunk": tip_r},
                    {"kind": "font", "id": "MyFace", "name": "My Face", "sha256": sha, "chunk": font_r},
                    {"kind": "pattern", "id": "p", "chunk": tip_r},
                    {"kind": "grain", "id": 4, "chunk": tip_r},
                    {"kind": "grain", "id": "g-bad", "chunk": {"offset": 0, "len": 3, "crc": 1}},
                    {"kind": "grain", "id": "g", "name": "Grain", "sha256": "not-hex", "chunk": tip_r},
                ]},
            "nodes": [{"id": "l", "name": "L", "tiles": [], "psd": {"chunk": rec_r, "pixelSig": "s", "compact": true, "slim": true}},
                      {"id": "g", "name": "G", "children": [], "psd": {"chunk": {"offset": 0, "len": 3, "crc": 9}}}]
        });
        seal(&m, &chunks)
    }

    fn bytes_of(u: &[u8], r: &serde_json::Value) -> Vec<u8> {
        let at = manifest_range(u).end + r["offset"].as_u64().unwrap() as usize;
        u[at..at + r["len"].as_u64().unwrap() as usize].to_vec()
    }

    #[test]
    fn records_and_assets_survive_a_resave() {
        let d = read_happypaint(&file()).unwrap();
        let again = write_happypaint(&d, None, "t").unwrap();
        let m = manifest_of(&again);
        assert_eq!(m["requires"], json!(["psd-compact"]));
        assert_eq!(m["minApp"], json!("0.241.24"));
        let l = &m["nodes"][0];
        assert_eq!(bytes_of(&again, &l["psd"]["chunk"]), b"psd-record-bytes");
        assert_eq!((l["psd"]["slim"].as_bool(), l["psd"]["pixelSig"].as_str()), (Some(true), Some("s")));
        assert!(m["nodes"][1].get("psd").is_none(), "a damaged record is dropped");
        assert_eq!(bytes_of(&again, &m["doc"]["psd"]["chunk"]), b"psd-shell");
        assert_eq!(m["doc"]["psd"]["layersIn"], "main");
        let assets = m["doc"]["assets"].as_array().unwrap();
        let ids: Vec<&str> = assets.iter().map(|a| a["id"].as_str().unwrap()).collect();
        assert_eq!(ids, vec!["custom:t1", "MyFace", "g"], "unknown kinds, bad ids and damaged chunks are dropped");
        assert_eq!(bytes_of(&again, &assets[0]["chunk"]), vec![7u8; 256]);
        assert_eq!(bytes_of(&again, &assets[1]["chunk"]), b"OTTO-font-bytes");
        assert_eq!(assets[1]["sha256"].as_str().unwrap().len(), 64);
        assert!(assets[2].get("sha256").is_none() && assets[2]["name"] == "Grain");
        assert_eq!(m["doc"]["fontLinks"][0]["family"], "Lobster");
        // And once more, from onepaint's own file.
        let thrice = write_happypaint(&read_happypaint(&again).unwrap(), None, "t").unwrap();
        assert_eq!(bytes_of(&thrice, &manifest_of(&thrice)["nodes"][0]["psd"]["chunk"]), b"psd-record-bytes");
    }

    #[test]
    fn a_full_record_needs_no_feature() {
        let d = read_happypaint(&file()).unwrap();
        let mut d = d;
        let Node::Layer(l) = &mut d.root[0] else { panic!() };
        l.extra.get_mut("psd").unwrap().as_object_mut().unwrap().remove("compact");
        d.extra.get_mut("psd").unwrap().as_object_mut().unwrap().remove("compact");
        let m = manifest_of(&write_happypaint(&d, None, "t").unwrap());
        assert!(m.get("requires").is_none() && m.get("minApp").is_none());
    }
}

/// Tiles encode in parallel; the file is the same bytes every time, and a
/// cached write equals a fresh one.
#[test]
fn writes_are_deterministic_and_cached_writes_match() {
    let mut d = Document::new_in(700, 600, None, Depth::Rgba8);
    d.root.clear();
    for i in 0..3 {
        let mut l = Layer::new(&format!("l{i}"));
        for y in (0..600).step_by(7) {
            fill(&mut l.pixels, 0, y, 700, 3, [0.1 * i as f32, 0.3, 0.5, 0.8]);
        }
        d.root.push(Node::Layer(l));
    }
    let a = write_happypaint(&d, None, "t").unwrap();
    assert_eq!(a, write_happypaint(&d, None, "t").unwrap());
    let mut cache = ChunkCache::default();
    write_happypaint_cached(&d, None, "t", &mut cache).unwrap();
    assert_eq!(a, write_happypaint_cached(&d, None, "t", &mut cache).unwrap());
}

/// 8-bit paint off the canvas is kept as the overflow chunk; paint inside
/// tiles that reach past the edge, but not past it, is not.
#[test]
fn off_canvas_paint_round_trips_in_8_bit() {
    let mut d = Document::new_in(300, 200, None, Depth::Rgba8);
    d.root.clear();
    let mut l = Layer::new("ink");
    fill(&mut l.pixels, 250, 150, 20, 20, [0.0, 0.0, 1.0, 1.0]);
    d.root.push(Node::Layer(l.clone()));
    let bytes = write_happypaint(&d, None, "t").unwrap();
    let m = manifest_of(&bytes);
    assert!(m["nodes"][0].get("overflow").is_none(), "nothing past the edge");

    fill(&mut l.pixels, 290, 190, 30, 25, [1.0, 0.0, 0.0, 1.0]);
    fill(&mut l.pixels, -40, -10, 5, 5, [0.0, 1.0, 0.0, 1.0]);
    d.root[0] = Node::Layer(l);
    let bytes = write_happypaint(&d, None, "t").unwrap();
    let m = manifest_of(&bytes);
    let r = &m["nodes"][0]["overflow"]["rect"];
    assert_eq!((r["x"].as_i64(), r["y"].as_i64(), r["width"].as_i64(), r["height"].as_i64()), (Some(-40), Some(-10), Some(360), Some(225)));
    let back = read_happypaint(&bytes).unwrap();
    let px = &back.root[0].as_layer().unwrap().pixels;
    assert!(px.get(310, 205)[0] > 0.99 && px.get(-38, -8)[1] > 0.99, "off-canvas paint is back");
    assert!(px.get(260, 160)[2] > 0.99, "and the canvas paint");
}

/// Off-canvas paint is kept between writes like the rest, and made anew when
/// the canvas under it changes though its tiles don't.
#[test]
fn cached_off_canvas_paint_follows_the_canvas() {
    for depth in [Depth::Rgba8, Depth::Rgba16F] {
        let mut d = Document::new_in(300, 300, None, depth);
        let Node::Layer(l) = &mut d.root[0] else { panic!("a layer") };
        for i in 0..700 {
            l.pixels.set(i - 100, i / 2 - 20, [0.25, 0.5, 0.0, 0.5]);
        }
        let mut cache = ChunkCache::default();
        let first = write_happypaint_cached(&d, None, "t", &mut cache).unwrap();
        assert!(write_happypaint_cached(&d, None, "t", &mut cache).unwrap() == first, "nothing changed");
        (d.width, d.height) = (200, 260);
        let resized = write_happypaint_cached(&d, None, "t", &mut cache).unwrap();
        assert!(resized == write_happypaint(&d, None, "t").unwrap(), "a smaller canvas");
        let Node::Layer(l) = &mut d.root[0] else { panic!("a layer") };
        l.pixels.set(-50, 5, [0.0, 0.0, 1.0, 1.0]);
        let painted = write_happypaint_cached(&d, None, "t", &mut cache).unwrap();
        assert!(painted == write_happypaint(&d, None, "t").unwrap(), "painted off the canvas");
        assert!(painted != resized);
    }
}
