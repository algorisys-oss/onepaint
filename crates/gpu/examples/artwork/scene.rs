//! The painting: sky, mountains, water, village, trees, a boat and the
//! finishing layers. Seeded, so every run paints the same picture.

use onepaint_color::Rgba;
use onepaint_doc::BlendMode::{self, *};
use onepaint_engine::{Command, LayerProps, Session};
use onepaint_stroke::StrokePoint;
use serde_json::json;
use std::f64::consts::{PI, TAU};
use std::path::Path;
use std::time::Instant;

const W: f64 = 4096.0;
const H: f64 = 3072.0;
/// Where the water starts.
const SHORE: f64 = 1900.0;

type Pt = [f64; 2];

struct Painter {
    s: Session,
    seed: u64,
    ids: Vec<String>,
    started: Instant,
}

impl Painter {
    fn run(&mut self, c: Command) {
        self.s.execute(c.clone()).unwrap_or_else(|e| panic!("{c:?}: {e}"));
    }

    fn json(&mut self, v: serde_json::Value) {
        self.run(serde_json::from_value(v).expect("a command"));
    }

    /// 0..1, from a small LCG.
    fn r(&mut self) -> f64 {
        self.seed = self.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.seed >> 33) as f64 / (1u64 << 31) as f64
    }

    fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.r()
    }

    /// Name the active layer, and log what the last one took.
    fn named(&mut self, name: &str, blend: BlendMode, opacity: f32, clipped: bool) {
        let id = self.s.active().to_string();
        self.ids.push(id.clone());
        let props = LayerProps {
            name: Some(name.into()),
            blend_mode: Some(blend),
            opacity: Some(opacity),
            clipped: Some(clipped),
            ..Default::default()
        };
        self.run(Command::SetLayerProps { id, props });
        eprintln!("{:6.1}s  {:2}  {name}", self.started.elapsed().as_secs_f64(), self.ids.len());
    }

    fn layer(&mut self, name: &str, blend: BlendMode, opacity: f32) {
        self.run(Command::AddLayer);
        self.named(name, blend, opacity, false);
    }

    /// A layer clipped to the one below.
    fn clip(&mut self, name: &str, blend: BlendMode, opacity: f32) {
        self.run(Command::AddLayer);
        self.named(name, blend, opacity, true);
    }

    fn adjust(&mut self, name: &str, kind: &str, params: serde_json::Value, opacity: f32) {
        self.json(json!({"type": "AddAdjustmentLayer", "kind": kind, "params": params}));
        self.named(name, Normal, opacity, false);
    }

    fn style(&mut self, preset: &str) {
        let (_, st) = onepaint_doc::styles::builtin_presets().into_iter().find(|(n, _)| *n == preset).expect("a style preset");
        let id = self.s.active().to_string();
        self.run(Command::SetLayerProps { id, props: LayerProps { styles: Some(Some(st.to_json())), ..Default::default() } });
    }

    fn color(&mut self, hex: &str) {
        self.run(Command::SetColor { rgba: Rgba::from_hex(hex).expect("a colour") });
    }

    fn brush(&mut self, id: &str, size: f64, hex: &str) {
        self.run(Command::SetBrush { preset_id: id.into() });
        self.run(Command::SetBrushSize { size });
        self.color(hex);
    }

    /// One stroke through `pts`, swelling in the middle.
    fn stroke(&mut self, pts: &[Pt]) {
        let n = pts.len().max(2) - 1;
        let at = |i: usize| {
            let f = i as f64 / n as f64;
            StrokePoint::at(pts[i][0], pts[i][1], 0.35 + 0.6 * (f * PI).sin(), i as f64 * 8.0)
        };
        self.s.stroke_begin(at(0));
        for i in 1..pts.len() {
            self.s.stroke_extend(&[at(i)]);
        }
        self.s.stroke_end();
    }

    /// A wavy stroke from `a` to `b`.
    fn wave(&mut self, a: Pt, b: Pt, amp: f64) {
        let ph = self.range(0.0, TAU);
        let turns = self.range(1.5, 4.0);
        let n = ((b[0] - a[0]).hypot(b[1] - a[1]) / 40.0).clamp(6.0, 90.0) as usize;
        let pts: Vec<Pt> = (0..=n)
            .map(|i| {
                let f = i as f64 / n as f64;
                let o = (ph + f * turns * TAU).sin() * amp;
                [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f + o]
            })
            .collect();
        self.stroke(&pts);
    }

    /// `n` wavy strokes across the box, with the colours in turn.
    #[allow(clippy::too_many_arguments)]
    fn scatter(&mut self, brush: &str, size: [f64; 2], hexes: &[&str], n: usize, x: [f64; 2], y: [f64; 2], len: f64, amp: f64) {
        for i in 0..n {
            let sz = self.range(size[0], size[1]);
            self.brush(brush, sz, hexes[i % hexes.len()]);
            let (px, py) = (self.range(x[0], x[1]), self.range(y[0], y[1]));
            let l = len * self.range(0.6, 1.3);
            let slope = self.range(-0.1, 0.1) * len;
            self.wave([px - l / 2.0, py], [px + l / 2.0, py + slope], amp);
        }
    }

    fn fill(&mut self, points: Vec<Pt>, hex: &str) {
        self.color(hex);
        self.run(Command::FillShape { points, opacity: 1.0, erase: false, antialias: true });
    }

    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, hex: &str) {
        self.fill(vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]], hex);
    }

    /// A jagged ridge line, closed along `base`.
    fn ridge(&mut self, y: f64, amp: f64, base: f64) -> Vec<Pt> {
        let ph: Vec<f64> = (0..6).map(|_| self.range(0.0, TAU)).collect();
        let mut v: Vec<Pt> = (0..=256)
            .map(|i| {
                let f = i as f64 / 256.0;
                let o: f64 = ph.iter().enumerate().map(|(k, p)| (p + f * TAU * 1.7f64.powi(k as i32)).sin() / 1.6f64.powi(k as i32)).sum();
                [f * W, y - o * amp * 0.5 - self.r() * amp * 0.08]
            })
            .collect();
        v.extend([[W, base], [0.0, base]]);
        v
    }
}

fn circle(cx: f64, cy: f64, r: f64) -> Vec<Pt> {
    (0..96).map(|i| i as f64 / 96.0 * TAU).map(|a| [cx + r * a.cos(), cy + r * a.sin()]).collect()
}

const MOON: Pt = [2950.0, 620.0];
/// The houses: left, floor, width, height.
const HOUSES: [[f64; 4]; 9] = [
    [180.0, 1960.0, 300.0, 330.0],
    [470.0, 1980.0, 260.0, 440.0],
    [760.0, 1970.0, 340.0, 300.0],
    [1080.0, 1990.0, 240.0, 520.0],
    [1330.0, 1965.0, 320.0, 360.0],
    [1660.0, 1985.0, 280.0, 270.0],
    [3080.0, 1980.0, 300.0, 380.0],
    [3370.0, 1965.0, 260.0, 300.0],
    [3620.0, 1990.0, 330.0, 450.0],
];

fn sky(p: &mut Painter) {
    // The document's first layer.
    p.named("Sky wash", Normal, 1.0, false);
    for (i, hex) in ["#141b3d", "#25285a", "#4a2f6e", "#7d3f78", "#b8566f", "#e27a62", "#f5a566", "#fbd08a"].into_iter().enumerate() {
        let y = i as f64 * 262.0;
        p.rect(0.0, y, W, H - y, hex);
    }
    for (i, hex) in ["#1c2149", "#382c65", "#653775", "#9b4a74", "#cf6868", "#ee9064", "#f8bb78"].into_iter().enumerate() {
        p.brush("soft-round", 420.0, hex);
        let y = (i as f64 + 1.0) * 262.0;
        p.wave([-200.0, y], [W + 200.0, y], 20.0);
    }
    p.layer("Nebula", Screen, 0.55);
    p.scatter("nebula", [380.0, 620.0], &["#5b4bd6", "#b0489e", "#2d7fc4"], 9, [0.0, W], [100.0, 800.0], 1100.0, 120.0);
    p.layer("Stars", Add, 0.9);
    p.scatter("starfield", [260.0, 420.0], &["#ffffff", "#cfe0ff"], 10, [0.0, W], [60.0, 850.0], 1500.0, 90.0);
    p.layer("Aurora", Add, 0.45);
    p.scatter("soft-airbrush", [160.0, 300.0], &["#38e0a0", "#3ac0e8", "#8a6cf0"], 10, [300.0, 2300.0], [350.0, 850.0], 1500.0, 130.0);
    p.layer("Moon", Normal, 1.0);
    p.fill(circle(MOON[0], MOON[1], 250.0), "#fdf3d2");
    p.clip("Moon craters", Multiply, 0.5);
    for _ in 0..26 {
        let (a, d, sz) = (p.range(0.0, TAU), p.range(0.0, 220.0), p.range(30.0, 110.0));
        p.brush("sponge", sz, "#c9b48a");
        let c = [MOON[0] + d * a.cos(), MOON[1] + d * a.sin()];
        p.wave(c, [c[0] + 30.0, c[1] + 20.0], 8.0);
    }
    p.layer("Moon glow", Screen, 0.7);
    p.brush("soft-airbrush", 900.0, "#ffe9b0");
    p.wave([MOON[0] - 40.0, MOON[1]], [MOON[0] + 40.0, MOON[1]], 10.0);
    p.layer("High clouds", Normal, 0.65);
    p.scatter("clouds", [180.0, 340.0], &["#f6b6a0", "#d98aa6", "#8f6aa8"], 16, [0.0, W], [700.0, 1250.0], 900.0, 40.0);
    p.layer("Low clouds", SoftLight, 0.8);
    p.scatter("clouds", [140.0, 260.0], &["#fff1d0", "#ffcf9e"], 14, [0.0, W], [1150.0, 1500.0], 1100.0, 30.0);
}

fn mountains(p: &mut Painter) {
    let far = p.ridge(1330.0, 330.0, SHORE + 40.0);
    p.layer("Far range", Normal, 1.0);
    p.fill(far, "#7c5f8f");
    p.clip("Far range texture", Overlay, 0.6);
    p.scatter("charcoal", [60.0, 130.0], &["#e0a0a0", "#3d2f5c"], 60, [0.0, W], [1100.0, 1850.0], 420.0, 60.0);
    p.layer("Far mist", Screen, 0.5);
    p.scatter("fog", [260.0, 420.0], &["#e9a98f", "#c78aa8"], 10, [0.0, W], [1500.0, 1700.0], 1400.0, 40.0);
    let mid = p.ridge(1540.0, 260.0, SHORE + 60.0);
    p.layer("Middle range", Normal, 1.0);
    p.fill(mid, "#4d4272");
    p.clip("Snow", HardLight, 0.7);
    p.scatter("soft-pastel", [24.0, 60.0], &["#f4e6ee", "#bba6d0"], 80, [0.0, W], [1300.0, 1620.0], 220.0, 40.0);
    p.layer("Middle mist", Screen, 0.45);
    p.scatter("smoke", [200.0, 340.0], &["#a884b8", "#e0a59a"], 9, [0.0, W], [1680.0, 1840.0], 1300.0, 30.0);
    let near = p.ridge(1760.0, 150.0, SHORE + 80.0);
    p.layer("Near hills", Normal, 1.0);
    p.fill(near, "#2c2f55");
    p.clip("Near hills brushwork", Normal, 0.8);
    p.scatter("bristle", [50.0, 110.0], &["#3c4a70", "#24274a", "#5a4a78"], 70, [0.0, W], [1650.0, 1950.0], 380.0, 30.0);
}

fn water(p: &mut Painter) {
    p.layer("Water", Normal, 1.0);
    for i in 0..12 {
        let y = SHORE + i as f64 * 100.0;
        let c = Rgba::new(0.55 - 0.036 * i as f32, 0.33 - 0.017 * i as f32, 0.47 - 0.014 * i as f32, 1.0);
        p.run(Command::SetColor { rgba: c });
        p.run(Command::FillShape { points: vec![[0.0, y], [W, y], [W, H], [0.0, H]], opacity: 1.0, erase: false, antialias: true });
    }
    p.clip("Water depth", Multiply, 0.6);
    p.scatter("watercolor", [180.0, 320.0], &["#3a4f8f", "#5a3f7f", "#274a74"], 22, [0.0, W], [2050.0, 3000.0], 1400.0, 30.0);
    p.clip("Ripples", Normal, 0.75);
    p.scatter("oil-paint", [18.0, 44.0], &["#f2a283", "#7d5c96", "#3a3c70", "#d9788a"], 150, [0.0, W], [1960.0, 3040.0], 420.0, 10.0);
    p.clip("Moon path", Screen, 0.8);
    for i in 0..70 {
        let y = SHORE + 20.0 + i as f64 * 15.0;
        let spread = 60.0 + i as f64 * 5.0;
        let (x, l, sz) = (MOON[0] + p.range(-spread, spread), p.range(60.0, 260.0), p.range(8.0, 22.0));
        p.brush("dry-ink", sz, "#ffe7ad");
        p.wave([x - l / 2.0, y], [x + l / 2.0, y], 4.0);
    }
    p.layer("Glitter", Add, 0.7);
    p.scatter("sparkle", [60.0, 130.0], &["#fff4cf", "#ffd0b0"], 16, [2300.0, 3600.0], [2000.0, 2900.0], 600.0, 60.0);
    p.layer("Shore foam", Normal, 0.7);
    p.scatter("chalk", [14.0, 30.0], &["#f4e3e0", "#c9b8d4"], 40, [0.0, W], [1985.0, 2040.0], 500.0, 8.0);
}

fn village(p: &mut Painter) {
    p.layer("Houses", Normal, 1.0);
    for (i, [x, y, w, h]) in HOUSES.into_iter().enumerate() {
        p.rect(x, y - h, w, h, ["#a86a5e", "#8f7a6a", "#6f6a86", "#b58a62", "#7d5668"][i % 5]);
    }
    p.clip("Wall shade", Multiply, 0.6);
    for [x, y, w, h] in HOUSES {
        p.brush("soft-round", 200.0, "#4a3b66");
        p.wave([x + w * 0.9, y - h], [x + w * 0.9, y], 4.0);
        p.wave([x, y - 10.0], [x + w, y - 10.0], 4.0);
    }
    p.clip("Plaster", Overlay, 0.7);
    p.scatter("grunge", [120.0, 200.0], &["#ffffff", "#30203c"], 26, [150.0, 3950.0], [1500.0, 1960.0], 300.0, 50.0);
    p.layer("Roofs", Normal, 1.0);
    for (i, [x, y, w, h]) in HOUSES.into_iter().enumerate() {
        let t = y - h;
        p.fill(vec![[x - 30.0, t + 10.0], [x + w * 0.5, t - w * 0.55], [x + w + 30.0, t + 10.0]], ["#5a2f3f", "#3d3558", "#6b3a35"][i % 3]);
    }
    p.clip("Roof tiles", Normal, 0.7);
    for [x, y, w, h] in HOUSES {
        for k in 0..7 {
            p.brush("comic-inker", 7.0, if k % 2 == 0 { "#24182e" } else { "#b06a5c" });
            let ty = y - h - f64::from(k) * w * 0.08;
            p.wave([x - 20.0, ty], [x + w + 20.0, ty], 4.0);
        }
    }
    p.layer("Windows", Normal, 1.0);
    let windows: Vec<Pt> = HOUSES
        .iter()
        .flat_map(|&[x, y, w, h]| {
            (0..(h / 130.0) as usize)
                .flat_map(move |r| (0..3).map(move |c| [x + w * (0.16 + 0.27 * c as f64), y - h + 45.0 + r as f64 * 125.0]))
        })
        .collect();
    for (i, w) in windows.iter().enumerate() {
        p.rect(w[0], w[1], 42.0, 62.0, if i % 4 == 0 { "#50406a" } else { "#ffd57a" });
    }
    p.style("Neon");
    p.layer("Window light", Add, 0.5);
    for w in windows.iter().step_by(2) {
        p.brush("glow", 170.0, "#ffb347");
        p.wave([w[0] + 15.0, w[1] + 30.0], [w[0] + 30.0, w[1] + 30.0], 2.0);
    }
    p.layer("Chimney smoke", Screen, 0.5);
    for i in [1usize, 3, 6, 8] {
        let [x, y, w, h] = HOUSES[i];
        p.brush("smoke", 120.0, "#c9b6d0");
        p.wave([x + w * 0.7, y - h - 60.0], [x + w * 0.7 + 260.0, y - h - 620.0], 50.0);
    }
}

fn trees(p: &mut Painter) {
    p.layer("Bank", Normal, 1.0);
    let mut bank: Vec<Pt> =
        (0..=64).map(|i| i as f64 / 64.0).map(|f| [f * 2300.0, 2560.0 + 420.0 * f * f + 26.0 * (f * 19.0).sin()]).collect();
    bank.extend([[2300.0, H], [0.0, H]]);
    p.fill(bank, "#1b2036");
    p.clip("Bank paint", Normal, 0.85);
    p.scatter("thick-paint", [50.0, 100.0], &["#2f3a4a", "#3d2f4c", "#23434a"], 50, [0.0, 2100.0], [2620.0, 3040.0], 380.0, 24.0);
    p.layer("Trunks", Normal, 1.0);
    let trunks = [260.0, 620.0, 1040.0];
    for x in trunks {
        for k in 0..5 {
            p.brush("dry-ink", 60.0 - f64::from(k) * 8.0, "#1a1424");
            let dx = (f64::from(k) - 2.0) * 130.0;
            p.wave([x, 2760.0], [x + dx, 1500.0 + f64::from(k % 3) * 120.0], 14.0);
        }
    }
    for (name, hexes, blend, n, size) in [
        ("Dark leaves", ["#18263a", "#1f3a3f"], Normal, 26, [150.0, 230.0]),
        ("Leaves", ["#2f5a4e", "#3d4f6e"], Normal, 24, [110.0, 180.0]),
        ("Lit leaves", ["#d98a5e", "#f0b46a"], Overlay, 20, [80.0, 140.0]),
    ] {
        p.layer(name, blend, 0.95);
        for x in trunks {
            p.scatter("foliage", size, &hexes, n / 3, [x - 260.0, x + 260.0], [1330.0, 1800.0], 380.0, 90.0);
        }
    }
    p.layer("Grass", Normal, 1.0);
    p.scatter("grass", [110.0, 190.0], &["#35604f", "#24404a", "#6a6a4a"], 26, [0.0, 2000.0], [2640.0, 3020.0], 600.0, 16.0);
    p.layer("Marigolds", Normal, 1.0);
    p.scatter("marigold", [70.0, 130.0], &["#ff9d2e", "#ffc94a", "#f2683c"], 14, [80.0, 1700.0], [2740.0, 3020.0], 480.0, 40.0);
    p.layer("Fireflies", Add, 0.9);
    p.scatter("embers", [60.0, 120.0], &["#ffe27a", "#c8ff8a"], 10, [100.0, 2200.0], [2000.0, 2800.0], 500.0, 80.0);
}

fn boat(p: &mut Painter) {
    p.layer("Hull", Normal, 1.0);
    p.fill(vec![[2380.0, 2420.0], [3420.0, 2380.0], [3240.0, 2640.0], [3080.0, 2690.0], [2620.0, 2690.0], [2470.0, 2600.0]], "#7a2f3a");
    p.clip("Planks", Normal, 0.9);
    for i in 0..9 {
        p.brush("thick-paint", 34.0, ["#a34a48", "#5c2433", "#c9705a"][i % 3]);
        let y = 2420.0 + i as f64 * 32.0;
        p.wave([2360.0, y], [3430.0, y - 25.0], 8.0);
    }
    p.layer("Sails", Normal, 1.0);
    p.fill(vec![[2930.0, 1560.0], [3380.0, 2300.0], [2940.0, 2330.0]], "#f3dcc0");
    p.fill(vec![[2890.0, 1640.0], [2880.0, 2320.0], [2500.0, 2300.0]], "#e8b79a");
    p.clip("Sail wash", Multiply, 0.8);
    p.scatter("watercolor", [90.0, 180.0], &["#d98a78", "#b98ab0", "#f0c08a"], 18, [2500.0, 3400.0], [1700.0, 2320.0], 420.0, 60.0);
    p.layer("Rigging", Normal, 1.0);
    let lines: [[Pt; 2]; 7] = [
        [[2910.0, 1500.0], [2910.0, 2420.0]],
        [[2910.0, 1510.0], [3420.0, 2380.0]],
        [[2910.0, 1510.0], [2390.0, 2410.0]],
        [[2940.0, 2330.0], [3400.0, 2310.0]],
        [[2880.0, 2320.0], [2480.0, 2305.0]],
        [[2930.0, 1560.0], [3380.0, 2300.0]],
        [[2890.0, 1640.0], [2500.0, 2300.0]],
    ];
    for [a, b] in lines {
        p.brush("manga-g-pen", 12.0, "#1d1426");
        p.wave(a, b, 1.5);
    }
    p.layer("Lantern", Add, 0.9);
    p.brush("glow", 380.0, "#ffae4a");
    p.wave([3360.0, 2320.0], [3380.0, 2330.0], 4.0);
}

fn finish(p: &mut Painter) {
    // Birds as vector shapes, some see-through.
    let birds: Vec<_> = (0..14)
        .map(|i| {
            let (x, y, s) = (p.range(1500.0, 2600.0), p.range(900.0, 1300.0), p.range(24.0, 60.0));
            json!({
                "id": format!("bird{i}"),
                "subpaths": [{"closed": false, "anchors": [
                    {"x": x - s, "y": y - s * 0.4, "outX": s * 0.5, "outY": -s * 0.3},
                    {"x": x, "y": y, "inX": -s * 0.2, "inY": -s * 0.5, "outX": s * 0.2, "outY": -s * 0.5},
                    {"x": x + s, "y": y - s * 0.4, "inX": -s * 0.5, "inY": -s * 0.3}]}],
                "stroke": {"kind": "plain", "size": 7.0, "color": [0.1, 0.08, 0.18], "opacity": 1.0},
                "opacity": 0.6 + 0.4 * p.r(),
            })
        })
        .collect();
    p.run(Command::CreateVectorLayer { name: None });
    p.named("Birds", Normal, 1.0, false);
    let id = p.s.active().to_string();
    p.json(json!({"type": "SetPathObjects", "id": id, "specs": birds}));
    p.json(json!({"type": "AddText", "spec": {
        "text": "Harbour at dusk", "fontFamily": "serif", "fontSizePx": 190.0, "color": "#ffe2a8", "x": 1980.0, "y": 2790.0}}));
    p.named("Title", Normal, 1.0, false);
    p.style("Gold");
    p.adjust("Colour balance", "color-balance", json!({"cyanRed": 0.08, "yellowBlue": -0.06, "cbShadowYB": 0.1}), 1.0);
    p.adjust("Vibrance", "vibrance", json!({"vibrance": 0.25, "vibSaturation": 0.05}), 0.8);
}

pub fn make(out: &Path) {
    let mut p = Painter { s: Session::new(W as u32, H as u32, None), seed: 20261228, ids: Vec::new(), started: Instant::now() };
    // Undo steps for every stroke would only fill memory here.
    p.s.set_history_budget(64 << 20);
    let mut groups = Vec::new();
    type Part = fn(&mut Painter);
    let parts: [(&str, Part); 7] = [
        ("Sky", sky),
        ("Mountains", mountains),
        ("Harbour", water),
        ("Village", village),
        ("Trees", trees),
        ("Boat", boat),
        ("Finish", finish),
    ];
    for (name, paint) in parts {
        let from = p.ids.len();
        paint(&mut p);
        groups.push((name, p.ids[from..].to_vec()));
    }
    let painted = p.started.elapsed();
    assert_eq!(p.ids.len(), 50, "the picture has 50 layers");
    // The adjustments in the last group must reach the layers below it.
    for (name, ids) in groups.into_iter().take(6) {
        p.run(Command::GroupLayers { ids });
        let id = p.s.active().to_string();
        p.run(Command::SetLayerProps { id, props: LayerProps { name: Some(name.into()), ..Default::default() } });
    }
    let bytes = p.s.save_happypaint().expect("save");
    std::fs::write(out, &bytes).expect("write the drawing");
    std::fs::write(out.with_extension("png"), p.s.export_png().expect("export")).expect("write the PNG");
    println!(
        "50 layers in 6 groups, {} MB of pixels, painted in {:.1} s; {} ({:.1} MB)",
        p.s.memory_use().pixels >> 20,
        painted.as_secs_f64(),
        out.display(),
        bytes.len() as f64 / 1e6
    );
}
