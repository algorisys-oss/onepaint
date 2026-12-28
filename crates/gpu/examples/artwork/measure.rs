//! Frame times on a real drawing. Each frame does what the app's canvas does
//! (`Canvas::composite_budgeted`, with its own level and budget code), then
//! waits for the GPU, so a time is a frame's whole work.

use onepaint_compose::program::TileProgram;
use onepaint_doc::Node;
use onepaint_engine::{Command, LayerProps, Session};
use onepaint_gpu::{CanvasGpu, ViewParams, compose::DEFAULT_BUDGET};
use onepaint_raster::Rect;
use onepaint_stroke::StrokePoint;
use std::collections::BTreeSet;
use std::path::Path;
use std::time::Instant;

#[allow(dead_code)]
#[path = "../../../../apps/onepaint/src/levels.rs"]
mod levels;
#[allow(dead_code)]
#[path = "../../../../apps/onepaint/src/progressive.rs"]
mod progressive;

const VIEW: [u32; 2] = [1920, 1080];
/// As in the app's `canvas.rs`.
const TILES_PER_FRAME: usize = 256;
const MAX_TILES_PER_FRAME: usize = 4096;
const WARM_TILES_PER_FRAME: usize = 64;

struct Frame {
    ms: f64,
    /// Planning and CPU compositing, inside `ms`.
    cpu: f64,
    /// Tiles the CPU compositor had to do.
    cpu_tiles: usize,
    /// Tiles on screen still waiting after this frame.
    behind: usize,
}

struct Rig {
    device: wgpu::Device,
    queue: wgpu::Queue,
    canvas: CanvasGpu,
    target: wgpu::TextureView,
    levels: levels::Levels,
    s: Session,
    scale: f64,
    offset: [f64; 2],
    rotation: f32,
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

impl Rig {
    fn new(s: Session) -> Option<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?;
        let info = adapter.get_info();
        println!("GPU: {} ({:?})", info.name, info.backend);
        let desc = wgpu::DeviceDescriptor { required_limits: adapter.limits(), ..Default::default() };
        let (device, queue) = pollster::block_on(adapter.request_device(&desc)).ok()?;
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let target = device
            .create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d { width: VIEW[0], height: VIEW[1], depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let mut canvas = CanvasGpu::new(&device, format);
        canvas.enable_compositor(&device, DEFAULT_BUDGET);
        if !canvas.ensure_size(&device, s.doc().width, s.doc().height) {
            return None;
        }
        canvas.set_space(s.doc().space());
        let mut rig = Self { device, queue, canvas, target, levels: Default::default(), s, scale: 1.0, offset: [0.0; 2], rotation: 0.0 };
        rig.look(rig.fit(), [0.5, 0.5]);
        Some(rig)
    }

    fn fit(&self) -> f64 {
        f64::from(VIEW[1]) / f64::from(self.s.doc().height)
    }

    /// Show the document at `scale` with the point `at` (0..1) in the middle.
    fn look(&mut self, scale: f64, at: [f64; 2]) {
        let d = [f64::from(self.s.doc().width), f64::from(self.s.doc().height)];
        self.scale = scale;
        self.offset = [0, 1].map(|i| f64::from(VIEW[i]) / 2.0 - at[i] * d[i] * scale);
    }

    fn frame(&mut self) -> Frame {
        let t = Instant::now();
        self.levels.dirty(self.s.take_dirty_tiles());
        let lod = levels::display_level(self.scale);
        let mut level = lod;
        let mut todo = self.levels.stale_at(lod).clone();
        if todo.is_empty() && !self.s.is_stroking() {
            todo = self.levels.rough().clone();
            level = 0;
        }
        let [x, y] = self.offset.map(|o| -o / self.scale);
        let size = VIEW.map(|v| f64::from(v) / self.scale);
        let visible = Rect::covering(x as f32, y as f32, (x + size[0]) as f32, (y + size[1]) as f32);
        let order = progressive::prioritize(&todo, visible, [x + size[0] / 2.0, y + size[1] / 2.0]);
        let n = order.len().min((TILES_PER_FRAME << (2 * level)).min(MAX_TILES_PER_FRAME));
        let (mut progs, cpu_keys) = self.s.plan(&order[..n]);
        progs.truncate(progressive::fit(progs.iter().map(|p| p.ops.len() + 1), progressive::GPU_OPS_PER_FRAME << (2 * level)));
        for p in &progs {
            self.levels.composited((p.tx, p.ty), level);
        }
        let mut uploads = Vec::new();
        let start = Instant::now();
        for chunk in cpu_keys.chunks(rayon_threads()) {
            uploads.extend(self.s.composite(chunk));
            chunk.iter().for_each(|k| self.levels.composited(*k, 0));
            if ms(start) >= progressive::BUDGET_MS {
                break;
            }
        }
        let cpu = ms(t);
        let done: Vec<_> = uploads.iter().map(|(k, _)| *k).collect();
        self.canvas.upload(&self.queue, &uploads);
        self.canvas.mip_tiles(&self.device, &self.queue, &done, 0);
        self.canvas.set_interactive(self.s.is_stroking());
        self.canvas.composite(&self.device, &self.queue, &progs, level as u32);
        let failed = self.canvas.take_failed();
        assert!(failed.is_empty(), "the GPU turned tiles down: {failed:?}");
        self.canvas.set_lod(lod as u32);
        self.present();
        let behind = self.levels.stale_at(lod).iter().filter(|k| visible.intersect(&Rect::from_tile(k.0, k.1)).is_some()).count();
        Frame { ms: ms(t), cpu, cpu_tiles: done.len(), behind }
    }

    fn present(&self) {
        self.canvas.set_view(
            &self.queue,
            &ViewParams {
                flip: [false; 2],
                origin: [0.0; 2],
                size: VIEW.map(|v| v as f32),
                offset: self.offset.map(|o| o as f32),
                scale: self.scale as f32,
                rotation: self.rotation,
                checker: 8.0,
                stage: [0.1, 0.1, 0.1, 1.0],
                checker_a: [0.85, 0.85, 0.85, 1.0],
                checker_b: [0.64, 0.64, 0.64, 1.0],
                time: 0.0,
            },
        );
        let mut enc = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: None,
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &self.target,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                })
                .forget_lifetime();
            self.canvas.draw(&mut pass);
        }
        self.queue.submit([enc.finish()]);
        self.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    }

    /// Frames until nothing is waiting, then the app's warm-up of the active layer.
    fn settle(&mut self) -> (usize, f64) {
        let t = Instant::now();
        let mut n = 0;
        loop {
            self.frame();
            n += 1;
            let lod = levels::display_level(self.scale);
            if self.levels.stale_at(lod).is_empty() && self.levels.rough().is_empty() {
                break;
            }
            assert!(n < 5000, "the canvas never settles");
        }
        let took = ms(t);
        let active = self.s.active().to_string();
        let keys: Vec<_> = self.s.doc().layer(&active).map(|l| l.pixels.tile_keys()).unwrap_or_default();
        for k in keys.chunks(WARM_TILES_PER_FRAME) {
            let progs: Vec<TileProgram> = self.s.plan(k).0.into_iter().filter(|p| p.split.is_some()).collect();
            self.canvas.warm(&self.device, &self.queue, &progs, levels::display_level(self.scale) as u32);
        }
        self.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        (n, took)
    }

    /// Time `n` frames, `step` before each.
    fn time(&mut self, name: &str, n: usize, mut step: impl FnMut(&mut Self, usize)) {
        let begun = Instant::now();
        let frames: Vec<Frame> = (0..n)
            // Slow frames need no more than a few seconds of them.
            .take_while(|&i| i < 8 || begun.elapsed().as_secs_f64() < 2.0)
            .map(|i| {
                let t = Instant::now();
                step(self, i);
                let act = ms(t);
                let mut f = self.frame();
                f.ms += act;
                f.cpu += act;
                f
            })
            .collect();
        let n = frames.len();
        let sorted = |f: fn(&Frame) -> f64| {
            let mut v: Vec<f64> = frames.iter().map(f).collect();
            v.sort_by(f64::total_cmp);
            v
        };
        let (all, cpu) = (sorted(|f| f.ms), sorted(|f| f.cpu));
        let over = all.iter().filter(|m| **m > 1000.0 / 60.0).count();
        let behind = sorted(|f| f.behind as f64)[n / 2];
        let cpu_tiles: usize = frames.iter().map(|f| f.cpu_tiles).sum();
        println!(
            "{name:<46} {:7.1} {:7.1} {:7.1} {:7.1} {:5}% {behind:8.0} {cpu_tiles:9}",
            all[n / 2],
            all[n * 95 / 100],
            all[n - 1],
            cpu[n / 2],
            over * 100 / n
        );
    }

    fn node(&self, name: &str) -> String {
        let ids = self.s.doc().layer_ids();
        ids.into_iter().find(|id| self.s.doc().layer(id).is_some_and(|l| l.name == name)).unwrap_or_else(|| panic!("no layer {name}"))
    }

    fn pick(&mut self, name: &str) -> String {
        let id = self.node(name);
        self.s.execute(Command::SetActiveLayer { id: id.clone() }).unwrap();
        self.settle();
        id
    }

    fn memory(&self, when: &str) {
        let gpu = self.device.generate_allocator_report().map_or(0, |r| r.total_allocated_bytes);
        let m = self.s.memory_use();
        println!(
            "memory {when}: process {} MB, layer pixels {} MB, undo {} MB, GPU {} MB",
            status_mb("VmRSS:"),
            m.pixels >> 20,
            m.history >> 20,
            gpu >> 20
        );
    }
}

fn rayon_threads() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get())
}

/// A line of `/proc/self/status`, in MB (0 off Linux).
fn status_mb(key: &str) -> u64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    s.lines().find_map(|l| l.strip_prefix(key)?.trim().strip_suffix(" kB")?.parse::<u64>().ok()).unwrap_or(0) / 1024
}

/// Open `file` and change nodes: each of `sets` is a node's name and the
/// `LayerProps` JSON to give it, as `Windows={"styles":null}`.
fn open(file: &Path, sets: &[&str]) -> Session {
    let bytes = std::fs::read(file).expect("read the drawing");
    let mut s = Session::new(16, 16, None);
    let t = Instant::now();
    s.open_happypaint(&bytes).expect("open");
    println!("open: {:.0} ms ({:.1} MB file)", ms(t), bytes.len() as f64 / 1e6);
    for set in sets {
        let (name, props) = set.split_once('=').expect("NAME=JSON");
        fn find(nodes: &[Node], name: &str) -> Option<String> {
            nodes.iter().find_map(|n| match n {
                Node::Layer(l) => (l.name == name).then(|| l.id.clone()),
                Node::Group(g) => {
                    if g.name == name {
                        Some(g.id.clone())
                    } else {
                        find(&g.children, name)
                    }
                }
            })
        }
        let id = find(&s.doc().root, name).unwrap_or_else(|| panic!("no layer {name}"));
        s.execute(Command::SetLayerProps { id, props: serde_json::from_str(props).expect("layer props") }).unwrap();
        println!("changed {set}");
    }
    s
}

/// Which layers keep tiles off the GPU: every tile of the drawing planned
/// with one layer shown at a time, then with all of them.
pub fn why(file: &Path, sets: &[&str]) {
    let mut s = open(file, sets);
    let keys: Vec<_> = s.doc().bounds().tiles().collect();
    let ids = s.doc().layer_ids();
    let show = |s: &mut Session, id: &str, visible: bool| {
        s.execute(Command::SetLayerProps { id: id.into(), props: LayerProps { visible: Some(visible), ..Default::default() } }).unwrap();
    };
    println!("all layers: {} of {} tiles on the CPU", s.plan(&keys).1.len(), keys.len());
    ids.iter().for_each(|id| show(&mut s, id, false));
    println!("none: {}", s.plan(&keys).1.len());
    for id in &ids {
        show(&mut s, id, true);
        let n = s.plan(&keys).1.len();
        if n > 0 {
            println!("{}: {n}", s.doc().layer(id).map_or("", |l| &l.name));
        }
        show(&mut s, id, false);
    }
    println!("adding them from the bottom:");
    let mut last = 0;
    for id in &ids {
        show(&mut s, id, true);
        let n = s.plan(&keys).1.len();
        if n != last {
            println!("{}: {last} -> {n}", s.doc().layer(id).map_or("", |l| &l.name));
        }
        last = n;
    }
}

pub fn run(file: &Path, sets: &[&str]) {
    let s = open(file, sets);
    let d = s.doc();
    println!("{} × {}, {} layers", d.width, d.height, d.layer_ids().len());
    let Some(mut r) = Rig::new(s) else {
        eprintln!("skipping: no GPU that fits the drawing");
        return;
    };
    let t = Instant::now();
    let mut n = 0;
    let mut worst = 0f64;
    loop {
        let f = r.frame();
        n += 1;
        worst = worst.max(f.ms);
        if f.behind == 0 {
            break;
        }
    }
    println!("whole picture on screen: {:.0} ms, {n} frames, worst {worst:.0} ms", ms(t));
    let (n, took) = r.settle();
    println!("then sharp at full size: {took:.0} ms, {n} frames");
    r.memory("after opening");

    println!(
        "\n{:<46} {:>7} {:>7} {:>7} {:>7} {:>6} {:>8} {:>9}",
        "ms a frame", "median", "p95", "worst", "cpu", ">16.7", "behind", "cpu tiles"
    );
    let fit = r.fit();
    r.time("pan, whole page", 120, |r, i| r.look(fit, [0.5 + 0.1 * (i as f64 * 0.1).sin(), 0.5]));
    r.time("rotate, whole page", 120, |r, i| r.rotation = i as f32 * 0.02);
    r.rotation = 0.0;
    r.time("zoom, whole page to 200%", 120, |r, i| r.look(fit * (2.0 / fit).powf(i as f64 / 119.0), [0.6, 0.6]));
    r.time("pan at 100%", 120, |r, i| r.look(1.0, [0.3 + 0.4 * i as f64 / 119.0, 0.6]));

    for (scale, zoom) in [(fit, "whole page"), (1.0, "100%")] {
        r.look(scale, [0.6, 0.65]);
        for layer in ["Sky wash", "Middle range", "Water", "Lantern"] {
            let id = r.pick(layer);
            r.time(&format!("opacity drag, {layer}, {zoom}"), 60, |r, i| {
                let props = LayerProps { opacity: Some(1.0 - 0.8 * i as f32 / 59.0), ..Default::default() };
                r.s.execute(Command::SetLayerProps { id: id.clone(), props }).unwrap();
            });
            let (n, took) = r.settle();
            println!("{:<46} {took:7.0} ms, {n} frames", "  then everything up to date");
        }
        let id = r.pick("Colour balance");
        r.time(&format!("colour balance drag, {zoom}"), 60, |r, i| {
            let params = serde_json::from_value(serde_json::json!({"cyanRed": i as f32 / 100.0})).unwrap();
            r.s.execute(Command::SetAdjustment { id: id.clone(), params }).unwrap();
        });
        r.settle();
    }

    r.look(1.0, [0.6, 0.65]);
    for (layer, brush, size) in [
        ("Ripples", "hard-round", 24.0),
        ("Ripples", "manga-g-pen", 14.0),
        ("Ripples", "oil-paint", 60.0),
        ("Middle range", "soft-airbrush", 300.0),
        ("Water depth", "watercolor", 200.0),
        ("Water", "thick-paint", 80.0),
    ] {
        r.pick(layer);
        r.s.execute(Command::SetBrush { preset_id: brush.into() }).unwrap();
        r.s.execute(Command::SetBrushSize { size }).unwrap();
        let (w, h) = (f64::from(r.s.doc().width), f64::from(r.s.doc().height));
        // A 240 Hz pen: four points a frame.
        let at = move |k: usize| {
            let f = k as f64 / 360.0;
            StrokePoint::at(w * (0.42 + 0.36 * f), h * (0.65 + 0.08 * (f * 20.0).sin()), 0.7, k as f64 * 4.2)
        };
        r.time(&format!("paint, {brush} {size} px on {layer}"), 90, |r, i| {
            if i == 0 {
                r.s.stroke_begin(at(0));
            }
            let pts: Vec<_> = (i * 4 + 1..=i * 4 + 4).map(at).collect();
            r.s.stroke_extend(&pts);
        });
        r.time("  lift the pen", 1, |r, _| r.s.stroke_end());
        r.settle();
        r.time("  undo", 1, |r, _| r.s.execute(Command::Undo).unwrap());
        r.settle();
    }
    r.memory("after working");
    let stale: BTreeSet<_> = r.levels.rough().clone();
    assert!(stale.is_empty());
    let t = Instant::now();
    let out = r.s.save_happypaint().expect("save");
    println!("save: {:.0} ms ({:.1} MB)", ms(t), out.len() as f64 / 1e6);
    println!("peak process memory: {} MB", status_mb("VmHWM:"));
}
