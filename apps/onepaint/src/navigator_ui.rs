//! Navigator (happypaint v0.217.0, `navigator-panel.tsx`): the whole drawing
//! small, with the part the canvas shows outlined. Press or drag on it to
//! centre the view there. Below it: zoom out, the zoom (100 % on a click),
//! zoom in, fit, and the two view mirrors, the View menu's own actions.
//!
//! The picture is composited on a worker from a copy-on-write snapshot, and
//! only once the drawing settles: a redraw waits [`REFRESH`] after the last
//! change, so a burst of edits costs one picture.

use crate::App;
use egui::{ColorImage, Pos2, Sense, Stroke, TextureHandle, TextureOptions, Ui, pos2, vec2};
use onepaint_engine::navigator::NavPicture;
use onepaint_engine::view::fit_thumbnail;
use onepaint_ui_kit::{Tokens, icons, widgets};
use std::sync::mpsc;

/// Seconds to wait after the last change before redrawing.
const REFRESH: f64 = 0.25;

/// What the picture shows: the edit marker, the drawing and its size, and
/// the thumbnail size.
type Key = ((u64, usize), String, [u32; 2], [usize; 2]);

#[derive(Default)]
pub struct Nav {
    tex: Option<TextureHandle>,
    /// What `tex` shows.
    shown: Option<Key>,
    /// What the worker is drawing.
    rx: Option<(Key, mpsc::Receiver<NavPicture>)>,
    /// A change seen and when, waiting for things to settle.
    seen: Option<(Key, f64)>,
}

impl Nav {
    /// Start, collect or schedule a redraw for `want`. Returns whether the
    /// UI should repaint soon to finish one.
    fn refresh(&mut self, app_session: &onepaint_engine::Session, ctx: &egui::Context, want: Key, now: f64) -> bool {
        if let Some((k, rx)) = &self.rx
            && let Ok(p) = rx.try_recv()
        {
            let img = ColorImage::from_rgba_unmultiplied(p.size, &p.rgba);
            match &mut self.tex {
                Some(t) => t.set(img, TextureOptions::LINEAR),
                None => self.tex = Some(ctx.load_texture("navigator", img, TextureOptions::LINEAR)),
            }
            self.shown = Some(k.clone());
            self.rx = None;
        }
        if self.shown.as_ref() == Some(&want) || self.rx.as_ref().is_some_and(|(k, _)| *k == want) {
            return self.rx.is_some();
        }
        match &self.seen {
            Some((k, at)) if *k == want => {
                // The first picture comes at once; later ones once settled.
                if self.rx.is_none() && (self.tex.is_none() || now - at >= REFRESH) {
                    let job = app_session.navigator_job();
                    let (tx, rx) = mpsc::channel();
                    let size = want.3;
                    std::thread::spawn(move || {
                        // The receiver is gone only if the panel moved on.
                        let _ = tx.send(job.run(size));
                    });
                    self.rx = Some((want, rx));
                }
            }
            _ => self.seen = Some((want, now)),
        }
        true
    }
}

pub fn panel(app: &mut App, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    crate::dock::fit_width(ui, 240.0);
    let now = ui.ctx().input(|i| i.time);
    let doc = [app.session.doc().width, app.session.doc().height];
    let room = [ui.available_width() as f64, 180.0];
    let Some((size, scale)) = fit_thumbnail([doc[0] as f64, doc[1] as f64], room) else {
        ui.label(egui::RichText::new("No drawing open.").color(t.fg_muted));
        return;
    };
    // Read at device pixels, so the picture is sharp on a HiDPI screen.
    let ppp = ui.ctx().pixels_per_point().min(2.0) as f64;
    let px = [((size[0] * ppp) as usize).clamp(1, doc[0] as usize), ((size[1] * ppp) as usize).clamp(1, doc[1] as usize)];
    let key: Key = (app.session.edit_marker(), app.session.doc().id.clone(), doc, px);
    if app.navigator.refresh(&app.session, ui.ctx(), key, now) {
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(REFRESH / 2.0));
    }
    // The picture, centred, and the view's outline over it.
    let (stage, _) = ui.allocate_exact_size(vec2(ui.available_width(), size[1] as f32), Sense::hover());
    let rect = egui::Rect::from_center_size(stage.center(), vec2(size[0] as f32, size[1] as f32));
    let resp = ui.interact(rect, ui.id().with("navigator-view"), Sense::click_and_drag());
    let label = "Canvas view: press or drag to move it";
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Slider, true, label));
    let resp = resp.on_hover_text(label);
    widgets::checker(ui.painter(), rect, 6.0);
    if let Some(tex) = &app.navigator.tex {
        let uv = egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter().image(tex.id(), rect, uv, egui::Color32::WHITE);
    }
    ui.painter().rect_stroke(rect, 0.0, Stroke::new(1.0, t.border), egui::StrokeKind::Outside);
    let to_thumb = |p: [f64; 2]| pos2(rect.left() + (p[0] * scale) as f32, rect.top() + (p[1] * scale) as f32);
    let quad: Vec<Pos2> = app.canvas.view.quad().iter().map(|p| to_thumb(*p)).collect();
    let clip = ui.painter().with_clip_rect(rect.expand(1.0));
    clip.add(egui::Shape::closed_line(quad, Stroke::new(1.5, t.accent)));
    if (resp.is_pointer_button_down_on() || resp.dragged())
        && let Some(p) = resp.interact_pointer_pos()
    {
        let d = [
            (((p.x - rect.left()) as f64) / scale).clamp(0.0, doc[0] as f64),
            (((p.y - rect.top()) as f64) / scale).clamp(0.0, doc[1] as f64),
        ];
        app.canvas.view.centre_on(d);
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if icons::button(ui, "minus", 28.0, false, "Zoom out").clicked() {
            crate::menus::zoom(app, 0.8);
        }
        let pct = format!("{:.0}%", app.canvas.view.scale * 100.0);
        if widgets::icon_label_button(ui, "zoom-in", &pct, false, true).on_hover_text("Actual size (100%)").clicked() {
            app.canvas.view.actual_pixels();
        }
        if icons::button(ui, "plus", 28.0, false, "Zoom in").clicked() {
            crate::menus::zoom(app, 1.25);
        }
        if icons::button(ui, "maximize-2", 28.0, false, "Fit to screen").clicked() {
            app.canvas.view.fit();
        }
        if icons::button(ui, "flip-horizontal", 28.0, app.canvas.view.flip[0], "Mirror left–right (view only)").clicked() {
            crate::menus::mirror(app, 0);
        }
        if icons::button(ui, "flip-vertical", 28.0, app.canvas.view.flip[1], "Mirror top–bottom (view only)").clicked() {
            crate::menus::mirror(app, 1);
        }
    });
}
