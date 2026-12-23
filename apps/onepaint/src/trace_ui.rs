//! Layer ▸ Image Trace… (happypaint v0.249.0): a paint layer's pixels
//! become filled shapes (or, in Centre line mode, strokes) on a new vector layer just above it, in one undo
//! step; the paint layer is left as it was. The dialog previews at a small
//! working size; tracing runs on a background thread, so the window never
//! waits on it.

use crate::App;
use egui::{RichText, TextureHandle, vec2};
use onepaint_engine::Command;
use onepaint_engine::vector::image_trace::{
    TRACE_MAX_PIXELS, TraceMode, TraceOptions, TraceResult, downsample_rgba, preview_rgba, trace_image,
};
use onepaint_licence::features::Feature;
use onepaint_ui_kit::{Tokens, inline, theme, widgets};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

/// Pixels the preview traces at most (the real trace uses `TRACE_MAX_PIXELS`).
pub const PREVIEW_MAX_PIXELS: usize = 640 * 640;
/// The preview's longest side on screen.
const PREVIEW_PX: f32 = 320.0;

/// A trace on the background thread: (final, options, result).
type Job = Receiver<(bool, TraceOptions, TraceResult)>;

/// The open Image Trace dialog.
pub struct TraceDialog {
    layer: String,
    name: String,
    w: usize,
    h: usize,
    rgba: Arc<Vec<u8>>,
    pub opts: TraceOptions,
    /// The options the preview shows (or is being made for).
    previewed: Option<TraceOptions>,
    job: Option<Job>,
    /// The final trace is running.
    pub tracing: bool,
    /// Shapes and points in the preview.
    pub stats: Option<(usize, usize)>,
    preview: Option<TextureHandle>,
    original: Option<TextureHandle>,
    show_original: bool,
}

impl TraceDialog {
    /// Still working (a preview or the final trace)?
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    fn spawn(&mut self, ctx: &egui::Context, final_trace: bool) {
        let (tx, rx) = channel();
        let (rgba, w, h, opts) = (Arc::clone(&self.rgba), self.w, self.h, self.opts);
        let max = if final_trace { TRACE_MAX_PIXELS } else { PREVIEW_MAX_PIXELS };
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let r = trace_image(&rgba, w, h, &opts, max);
            let _ = tx.send((final_trace, opts, r));
            ctx.request_repaint();
        });
        self.job = Some(rx);
        self.tracing = final_trace;
        if !final_trace {
            self.previewed = Some(self.opts);
        }
    }

    fn preview_size(&self) -> (u32, u32) {
        let k = (PREVIEW_PX / self.w.max(self.h).max(1) as f32).min(1.0);
        (((self.w as f32 * k).round() as u32).max(1), ((self.h as f32 * k).round() as u32).max(1))
    }
}

fn texture(ctx: &egui::Context, name: &str, rgba: &[u8], w: u32, h: u32) -> Option<TextureHandle> {
    (rgba.len() == (w * h * 4) as usize).then(|| {
        let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba);
        ctx.load_texture(name, img, egui::TextureOptions::LINEAR)
    })
}

/// The layer's pixels over white at the preview size.
fn original_view(rgba: &[u8], w: usize, h: usize, out: (u32, u32)) -> (Vec<u8>, u32, u32) {
    let (small, sw, sh, _) = downsample_rgba(rgba, w, h, (out.0 * out.1) as usize);
    let over_white = small
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| {
            let a = u32::from(p[3]);
            let mix = |c: u8| ((u32::from(c) * a + 255 * (255 - a) + 127) / 255) as u8;
            [mix(p[0]), mix(p[1]), mix(p[2]), 255]
        })
        .collect();
    (over_white, sw as u32, sh as u32)
}

/// Open Image Trace on the active layer.
pub fn open(app: &mut App, now: f64) {
    if !app.require(Feature::VectorLayers) {
        return;
    }
    let layer = app.session.active().to_string();
    let Some((rgba, w, h)) = app.session.layer_straight_srgb8(&layer) else {
        app.notify("Image Trace works on a paint layer — select one with a picture on it", now);
        return;
    };
    if !rgba.as_chunks::<4>().0.iter().any(|p| p[3] >= 128) {
        app.notify("That layer is empty — nothing to trace", now);
        return;
    }
    let name = app.session.doc().layer(&layer).map(|l| l.name.clone()).unwrap_or_default();
    app.trace = Some(TraceDialog {
        layer,
        name,
        w,
        h,
        rgba: Arc::new(rgba),
        opts: app.settings.image_trace,
        previewed: None,
        job: None,
        tracing: false,
        stats: None,
        preview: None,
        original: None,
        show_original: false,
    });
}

/// Put the final trace on a new vector layer; false if nothing was traced.
fn place(app: &mut App, d: &TraceDialog, r: TraceResult, now: f64) -> bool {
    if r.specs.is_empty() {
        app.notify("Nothing traced — try fewer colours, a different threshold, or turn off Ignore white", now);
        return false;
    }
    let (shapes, anchors) = (r.specs.len(), r.anchors);
    match app.session.execute(Command::TraceToLayer { source: d.layer.clone(), specs: r.specs }) {
        Ok(_) => {
            let s = if shapes == 1 { "" } else { "s" };
            app.notify(format!("Traced {shapes} shape{s} ({anchors} points) onto a new vector layer"), now);
            true
        }
        Err(e) => {
            app.notify(format!("Image Trace failed: {e}"), now);
            false
        }
    }
}

/// The dialog, while one is open.
pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(mut d) = app.trace.take() else { return };
    let now = ctx.input(|i| i.time);
    // A finished job: the preview, or the result to place.
    if let Some(rx) = &d.job
        && let Ok((final_trace, opts, r)) = rx.try_recv()
    {
        d.job = None;
        d.tracing = false;
        if final_trace {
            app.settings.image_trace = opts;
            if place(app, &d, r, now) {
                return;
            }
        } else {
            let (pw, ph) = d.preview_size();
            d.stats = Some((r.specs.len(), r.anchors));
            d.preview = texture(ctx, "image-trace-preview", &preview_rgba(&r.specs, d.w as f64, pw, ph), pw, ph);
        }
    }
    // A preview for the options as they are now, once the last one is in.
    if d.job.is_none() && d.previewed != Some(d.opts) {
        d.spawn(ctx, false);
    }
    if d.original.is_none() {
        let (px, w, h) = original_view(&d.rgba, d.w, d.h, d.preview_size());
        d.original = texture(ctx, "image-trace-original", &px, w, h);
    }
    let t = Tokens::get(ctx);
    let mut close = false;
    let mut trace = false;
    let modal = egui::Modal::new(egui::Id::new("image-trace")).backdrop_color(t.shadow).frame(egui::Frame::NONE).show(ctx, |ui| {
        widgets::popover_frame(ui).show(ui, |ui| {
            ui.set_width(360.0);
            ui.label(RichText::new("Image Trace").font(theme::semibold(15.0)).color(t.fg));
            ui.add_space(4.0);
            let lines = d.opts.mode == TraceMode::Centerline;
            ui.label(
                RichText::new(format!(
                    "“{}” becomes {} on a new vector layer above it. The layer itself is not changed.",
                    d.name,
                    if lines { "strokes" } else { "filled shapes" }
                ))
                .color(t.fg_muted),
            );
            ui.add_space(8.0);
            let (pw, ph) = d.preview_size();
            let shown = if d.show_original { &d.original } else { &d.preview };
            let (rect, _) = ui.allocate_exact_size(vec2(pw as f32, ph as f32), egui::Sense::hover());
            match shown {
                Some(tex) => {
                    ui.painter().image(
                        tex.id(),
                        rect,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        egui::Color32::WHITE,
                    );
                }
                None => {
                    ui.painter().rect_filled(rect, 4.0, t.bg_elevated);
                }
            }
            ui.horizontal(|ui| {
                let status = if d.tracing {
                    "Tracing…".to_string()
                } else if let Some((s, a)) = d.stats {
                    let p = if s == 1 { "" } else { "s" };
                    format!("{s} {}{p} · {a} points", if lines { "line" } else { "shape" })
                } else {
                    "Previewing…".to_string()
                };
                ui.label(RichText::new(status).font(theme::medium(12.0)).color(t.fg_muted));
                widgets::toggle(ui, &mut d.show_original, "Show original");
            });
            ui.add_space(6.0);
            let o = &mut d.opts;
            ui.horizontal(|ui| {
                ui.label(RichText::new("Mode").color(t.fg_muted));
                if inline::chip(ui, "Colour", o.mode == TraceMode::Colour).clicked() {
                    o.mode = TraceMode::Colour;
                }
                if inline::chip(ui, "Black and white", o.mode == TraceMode::Bw).clicked() {
                    o.mode = TraceMode::Bw;
                }
                if inline::chip(ui, "Centre line", o.mode == TraceMode::Centerline)
                    .on_hover_text("Ink lines to strokes along their middles")
                    .clicked()
                {
                    o.mode = TraceMode::Centerline;
                }
            });
            if o.mode == TraceMode::Centerline {
                ui.label(
                    RichText::new(
                        "For line art: each inked line becomes one stroke along its middle, as wide as the line, with its taper as a width profile.",
                    )
                    .font(theme::medium(12.0))
                    .color(t.fg_muted),
                );
            }
            let slide =
                |ui: &mut egui::Ui, label: &str, v: &mut f64, r: std::ops::RangeInclusive<f32>, step: f64, unit: &str, tip: &str| {
                    let mut f = *v as f32;
                    widgets::slider_row(ui, label, &mut f, r, |x| format!("{}{unit}", (f64::from(x) / step).round() * step))
                        .on_hover_text(tip);
                    *v = (f64::from(f) / step).round() * step;
                };
            if o.mode == TraceMode::Colour {
                let mut n = o.colours as f64;
                slide(ui, "Colours", &mut n, 2.0..=16.0, 1.0, "", "How many colours the picture is reduced to: one shape each");
                o.colours = n as usize;
                widgets::toggle(ui, &mut o.ignore_white, "Ignore white (leave the paper empty)");
            } else {
                let mut th = f64::from(o.threshold);
                let tip = if o.mode == TraceMode::Centerline {
                    "Pixels darker than this are ink"
                } else {
                    "Pixels darker than this become black shapes"
                };
                slide(ui, "Threshold", &mut th, 1.0..=254.0, 1.0, "", tip);
                o.threshold = th as u8;
            }
            slide(
                ui,
                "Fit",
                &mut o.tolerance,
                0.25..=4.0,
                0.25,
                " px",
                "How far a curve may stray from the pixels, in px: higher is smoother, with fewer points",
            );
            slide(
                ui,
                "Corners",
                &mut o.corner,
                20.0..=150.0,
                5.0,
                "°",
                "Turns sharper than this angle stay corners: lower keeps more corners",
            );
            slide(ui, "Noise", &mut o.noise, 0.0..=400.0, 1.0, " px²", "Specks and holes smaller than this area (px²) are left out");
            ui.add_space(12.0);
            ui.add_enabled_ui(!d.tracing, |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::primary_button(ui, "Trace", 80.0).clicked() {
                        trace = true;
                    }
                    if widgets::secondary_button(ui, "Cancel", 80.0).clicked() {
                        close = true;
                    }
                    if widgets::secondary_button(ui, "Reset", 80.0).clicked() {
                        d.opts = TraceOptions::default();
                    }
                });
            });
        });
    });
    // Esc or a click off the dialog cancels, unless a button answered.
    if modal.should_close() && !d.tracing && !trace {
        close = true;
    }
    if close {
        // A job still running finishes into a dropped channel.
        return;
    }
    if trace && !d.tracing {
        d.spawn(ctx, true);
    }
    app.trace = Some(d);
}
