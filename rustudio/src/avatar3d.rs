use std::sync::{Arc, mpsc};
use egui::{Rect, RichText, Vec2};
use crate::account::{Result, RobloxSession};
use crate::avatar_model::{self, Scene};
use crate::avatar3d_gpu::{Camera, Gpu};
use crate::style;

pub(crate) struct Viewer {
    pub three_dimensional: bool,
    pub loading: bool,
    pub error: Option<String>,
    user: Option<u64>,
    session: Option<Arc<RobloxSession>>,
    scene: Option<Scene>,
    gpu: Option<Gpu>,
    camera: Camera,
    revision: u64,
    generation: u64,
    requested: bool,
    tx: mpsc::Sender<(u64, Result<Scene>)>,
    rx: mpsc::Receiver<(u64, Result<Scene>)>,
    offline: bool,
}

impl Viewer {
    pub fn new(offline: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        Self { three_dimensional: true, loading: false, error: None, user: None, session: None,
            scene: Some(Scene::mannequin()), gpu: None, camera: Camera::default(), revision: 0, generation: 0,
            requested: false, tx, rx, offline }
    }
    pub fn install_gpu(&mut self, state: &eframe::egui_wgpu::RenderState) {
        if self.gpu.is_none() { self.gpu = Some(Gpu::new(state.clone())); }
    }
    pub fn authenticated(&self) -> bool { self.session.is_some() }
    pub fn sync_user(&mut self, user: Option<u64>, session: Option<Arc<RobloxSession>>) {
        let same_session = matches!((&self.session, &session), (None, None))
            || matches!((&self.session, &session), (Some(a), Some(b)) if Arc::ptr_eq(a, b));
        if self.user == user && same_session { return }
        self.user = user; self.session = session;
        self.generation += 1; self.revision += 1;
        self.loading = false; self.requested = false; self.error = None;
        self.camera = Camera::default();
        self.scene = user.is_none().then(Scene::mannequin);
        // Immediately drop the previous account's GPU buffers as well as its CPU model.
        if let Some(gpu) = &mut self.gpu { gpu.upload(self.scene.as_ref(), self.revision); }
    }
    pub fn refresh(&mut self, ctx: &egui::Context) {
        self.generation += 1;
        self.requested = true; self.loading = false; self.error = None;
        let Some(user) = self.user else { return };
        if self.offline { self.error = Some("Offline".into()); return }
        let Some(session) = self.session.clone() else {
            self.error = Some("Log in to view this avatar in 3D.".into()); return;
        };
        self.loading = true;
        let (generation, tx, ctx) = (self.generation, self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = avatar_model::load(&session, user);
            let _ = tx.send((generation, result));
            ctx.request_repaint();
        });
    }
    pub fn invalidate(&mut self) {
        self.generation += 1; self.revision += 1;
        self.requested = false; self.loading = false; self.error = None; self.scene = None;
    }
    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((generation, result)) = self.rx.try_recv() {
            if generation != self.generation { continue }
            self.loading = false;
            match result {
                Ok(scene) => { self.scene = Some(scene); self.revision += 1; self.error = None; }
                Err(error) => { crate::diagnostics::event("avatar3d", &error); self.error = Some(error); }
            }
            ctx.request_repaint();
        }
    }
    pub fn reset_camera(&mut self) { self.camera = Camera::default(); }
    pub fn show(&mut self, ui: &mut egui::Ui, size: Vec2) {
        if !self.requested && self.user.is_some() { self.refresh(ui.ctx()); }
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
        ui.painter().rect_filled(rect, 8.0, style::colors(ui.ctx()).hover);
        if response.dragged() { self.camera.drag(response.drag_motion()); }
        if response.hovered() {
            let (scroll, zoom) = ui.input_mut(|input| {
                let scroll = input.smooth_scroll_delta.y;
                input.smooth_scroll_delta = Vec2::ZERO;
                (scroll, input.zoom_delta())
            });
            self.camera.zoom((scroll * 0.002).exp() * zoom);
        }
        if response.double_clicked() { self.reset_camera(); }
        response.on_hover_text("Drag to rotate · Scroll or pinch to zoom · Double-click to reset");
        if let Some(gpu) = &mut self.gpu {
            if gpu.revision != self.revision { gpu.upload(self.scene.as_ref(), self.revision); }
            let ppp = ui.ctx().pixels_per_point();
            let size = [(rect.width() * ppp).round().clamp(1.0, 2048.0) as u32, (rect.height() * ppp).round().clamp(1.0, 2048.0) as u32];
            let texture = gpu.render(size, &self.camera);
            ui.put(rect, egui::Image::new((texture, rect.size())).corner_radius(8.0).sense(egui::Sense::hover()));
        }
        if self.loading {
            ui.put(Rect::from_center_size(rect.center(), Vec2::splat(28.0)), egui::Spinner::new());
        }
        if let Some(error) = &self.error {
            let error_rect = Rect::from_min_max(egui::pos2(rect.left() + 16.0, rect.bottom() - 64.0), rect.right_bottom() - Vec2::splat(16.0));
            ui.put(error_rect, egui::Label::new(RichText::new(error).size(12.0).color(style::colors(ui.ctx()).muted)).wrap());
        }
        if self.gpu.is_none() { style::icon(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(64.0)), "avatar", style::colors(ui.ctx()).muted); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn switching_users_discards_old_model_results_and_never_substitutes_a_mannequin() {
        let ctx = egui::Context::default();
        let mut viewer = Viewer::new(true);
        let old = viewer.generation;
        viewer.sync_user(Some(1), None);
        viewer.tx.send((old, Ok(Scene::mannequin()))).unwrap();
        viewer.poll(&ctx);
        assert!(viewer.scene.is_none());
        viewer.refresh(&ctx);
        assert!(!viewer.loading);
        assert_eq!(viewer.error.as_deref(), Some("Offline"));
        viewer.sync_user(None, None);
        assert!(viewer.scene.is_some());
        assert!(viewer.error.is_none());
    }
}
