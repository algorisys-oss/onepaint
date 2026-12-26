//! Hot-path benches (AGENTS.md: a >5% regression needs a justification).
#![allow(clippy::unwrap_used)]

use criterion::{Criterion, black_box, criterion_group, criterion_main};
use onepaint_brush::{Dab, rasterize_dab};
use onepaint_color::Rgba;
use onepaint_engine::{Command, Session};
use onepaint_raster::Surface;
use onepaint_stroke::StrokePoint;

fn dabs(c: &mut Criterion) {
    for r in [6.0, 30.0, 120.0, 500.0] {
        let d = Dab {
            x: 300.0,
            y: 300.0,
            radius: r,
            alpha: 0.5,
            rotation: 0.3,
            aspect: 0.8,
            hardness: 0.6,
            color: [0.2, 0.4, 0.8],
            grain_off: [0.0; 2],
        };
        c.bench_function(&format!("rasterize_dab r{r}"), |b| {
            let mut s = Surface::new();
            b.iter(|| rasterize_dab(&mut s, black_box(&d), false, None))
        });
    }
}

fn composite(c: &mut Criterion) {
    let mut s = Session::new(2048, 1536, Some(Rgba::WHITE));
    for _ in 0..4 {
        s.execute(Command::AddLayer).unwrap();
        s.stroke_begin(StrokePoint::at(10.0, 10.0, 1.0, 0.0));
        s.stroke_extend(&[StrokePoint::at(2000.0, 1500.0, 1.0, 500.0)]);
        s.stroke_end();
    }
    c.bench_function("composite one tile, 6 layers", |b| b.iter(|| s.composite(black_box(&[(3, 2)]))));
    let all: Vec<_> = s.doc().bounds().tiles().collect();
    c.bench_function("composite 2048x1536, 6 layers", |b| b.iter(|| s.composite(black_box(&all))));
    // A 4×2 manga page: every panel's clip is derived per tile (spec 30).
    s.execute(Command::CreatePanelGrid { rows: 4, cols: 2, gutter: 24.0, margin: 40.0, border: 4.0 }).unwrap();
    c.bench_function("composite 2048x1536, 4x2 panel page", |b| b.iter(|| s.composite(black_box(&all))));
}

fn stroke(c: &mut Criterion) {
    c.bench_function("hard-round 24px stroke, 100 events + end", |b| {
        b.iter(|| {
            let mut s = Session::new(1024, 1024, None);
            s.stroke_begin(StrokePoint::at(10.0, 500.0, 0.5, 0.0));
            for i in 1..=100 {
                s.stroke_extend(&[StrokePoint::at(10.0 + i as f64 * 9.0, 500.0, 0.8, i as f64 * 8.0)]);
            }
            s.stroke_end();
        })
    });
    // A wet preset paints through the smudge path (pickup, reservoir, pigment mix).
    c.bench_function("oil-paint 24px stroke, 100 events + end", |b| {
        let oil = onepaint_brush::preset("oil-paint").expect("built-in preset");
        b.iter(|| {
            let mut s = Session::new(1024, 1024, Some(Rgba::WHITE));
            let _ = s.execute(Command::SetBrushPreset { preset: Box::new(oil.clone()) });
            let _ = s.execute(Command::SetBrushSize { size: 24.0 });
            s.stroke_begin(StrokePoint::at(10.0, 500.0, 0.5, 0.0));
            for i in 1..=100 {
                s.stroke_extend(&[StrokePoint::at(10.0 + i as f64 * 9.0, 500.0, 0.8, i as f64 * 8.0)]);
            }
            s.stroke_end();
        })
    });
    // Exit taper: each frame also redraws the live tail (34 px) into the
    // preview. A frame every 4 events: a 240 Hz pen at 60 fps.
    c.bench_function("g-pen 14px stroke, 100 events in 25 frames + end", |b| {
        let gpen = onepaint_brush::preset("manga-g-pen").expect("built-in preset");
        b.iter(|| {
            let mut s = Session::new(1024, 1024, None);
            let _ = s.execute(Command::SetBrushPreset { preset: Box::new(gpen.clone()) });
            s.stroke_begin(StrokePoint::at(10.0, 500.0, 0.5, 0.0));
            for i in 1..=100 {
                s.stroke_extend(&[StrokePoint::at(10.0 + i as f64 * 9.0, 500.0, 0.8, i as f64 * 8.0)]);
                if i % 4 == 0 {
                    black_box(s.take_dirty_tiles());
                }
            }
            s.stroke_end();
        })
    });
    // Impasto: the same stroke also stamps and records the height field.
    c.bench_function("thick-paint 24px stroke, 100 events + end", |b| {
        let thick = onepaint_brush::preset("thick-paint").expect("built-in preset");
        b.iter(|| {
            let mut s = Session::new(1024, 1024, None);
            let _ = s.execute(Command::SetBrushPreset { preset: Box::new(thick.clone()) });
            let _ = s.execute(Command::SetBrushSize { size: 24.0 });
            s.stroke_begin(StrokePoint::at(10.0, 500.0, 0.5, 0.0));
            for i in 1..=100 {
                s.stroke_extend(&[StrokePoint::at(10.0 + i as f64 * 9.0, 500.0, 0.8, i as f64 * 8.0)]);
            }
            s.stroke_end();
        })
    });
}

fn wet(c: &mut Criterion) {
    // One live-watercolour wash (~600 × 60 px), then the cost of one 16 ms sim step.
    let mut s = Session::new(1024, 1024, None);
    let _ = s.execute(Command::SetBrushPreset { preset: Box::new(onepaint_brush::preset("watercolor-live").expect("built-in preset")) });
    let _ = s.execute(Command::SetBrushSize { size: 40.0 });
    s.stroke_begin(StrokePoint::at(200.0, 500.0, 0.6, 0.0));
    for i in 1..=100 {
        s.stroke_extend(&[StrokePoint::at(200.0 + i as f64 * 6.0, 500.0, 0.6, i as f64 * 8.0)]);
    }
    s.stroke_end();
    let mut now = 0.0;
    s.wet_tick(now);
    c.bench_function("wet sim step, 600px wash", |b| {
        b.iter(|| {
            now += 16.0;
            s.wet_tick(black_box(now))
        })
    });
}

/// Region tools on a 4096² page (they'd move to compute passes if slow):
/// the wand, the paint bucket, feathering and growing a selection.
fn regions(c: &mut Criterion) {
    use onepaint_selection::{Mode, ellipse_polygon};
    let mut s = Session::new(4096, 4096, Some(Rgba::WHITE));
    s.execute(Command::AddLayer).unwrap();
    s.execute(Command::SetBrushSize { size: 60.0 }).unwrap();
    for k in 0..6 {
        let y = 300.0 + k as f64 * 600.0;
        s.stroke_begin(StrokePoint::at(100.0, y, 1.0, 0.0));
        s.stroke_extend(&[StrokePoint::at(4000.0, y + 300.0, 1.0, 500.0)]);
        s.stroke_end();
    }
    let mut g = c.benchmark_group("regions 4096²");
    g.sample_size(10);
    for (name, contiguous) in [("wand, contiguous", true), ("wand, global", false)] {
        g.bench_function(name, |b| {
            b.iter(|| {
                let cmd =
                    Command::SelectByColor { x: 50, y: 50, tolerance: 0.2, mode: Mode::Replace, contiguous, sample_all: true, gap: 0 };
                s.execute(black_box(cmd)).unwrap();
            })
        });
    }
    // A click on a stroke: the region is one band, not the page.
    g.bench_function("wand, contiguous, on a stroke", |b| {
        b.iter(|| {
            let cmd =
                Command::SelectByColor { x: 400, y: 323, tolerance: 0.2, mode: Mode::Replace, contiguous: true, sample_all: true, gap: 0 };
            s.execute(black_box(cmd)).unwrap();
        })
    });
    s.execute(Command::Deselect).unwrap();
    g.bench_function("paint bucket on a stroke", |b| {
        b.iter(|| {
            s.execute(black_box(Command::Fill { x: 400, y: 323, tolerance: 0.2, grow: 0, gap: 0 })).unwrap();
            s.execute(Command::Undo).unwrap();
        })
    });
    g.bench_function("paint bucket", |b| {
        b.iter(|| {
            s.execute(black_box(Command::Fill { x: 50, y: 50, tolerance: 0.2, grow: 0, gap: 0 })).unwrap();
            s.execute(Command::Undo).unwrap();
        })
    });
    let oval = vec![ellipse_polygon([500.0, 500.0], [3600.0, 3600.0])];
    s.execute(Command::SelectShape { contours: oval, mode: Mode::Replace, antialias: false }).unwrap();
    g.bench_function("feather 30 px", |b| {
        b.iter(|| {
            s.execute(black_box(Command::SetFeather { radius: 30.0 })).unwrap();
            s.execute(Command::SetFeather { radius: 0.0 }).unwrap();
        })
    });
    g.bench_function("grow 10 px", |b| {
        b.iter(|| {
            s.execute(black_box(Command::GrowSelection { delta: 10 })).unwrap();
            s.execute(Command::Undo).unwrap();
        })
    });
    g.finish();
}

criterion_group!(benches, dabs, composite, stroke, wet, regions);
criterion_main!(benches);
