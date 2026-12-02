use std::sync::{Arc, mpsc};
use egui::{Rect, Vec2};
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
    draft: Option<crate::avatar_api::Avatar>,
    image: Option<egui::TextureHandle>,
    due: Option<std::time::Instant>,
    camera: Camera,
    revision: u64,
    generation: u64,
    requested: bool,
    tx: mpsc::Sender<(u64, Result<avatar_model::Preview>)>,
    rx: mpsc::Receiver<(u64, Result<avatar_model::Preview>)>,
    offline: bool,
}

impl Viewer {
    pub fn new(offline: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        Self { three_dimensional: true, loading: false, error: None, user: None, session: None,
            scene: Some(Scene::mannequin()), gpu: None, camera: Camera::default(), revision: 0, generation: 0,
            draft: None, image: None, due: None,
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
        self.draft = None; self.image = None; self.due = None;
        // Immediately drop the previous account's GPU buffers as well as its CPU model.
        if let Some(gpu) = &mut self.gpu { gpu.upload(self.scene.as_ref(), self.revision); }
    }
    pub fn previewing(&self) -> bool { self.draft.is_some() }
    pub fn sync_draft(&mut self, draft: Option<&crate::avatar_api::Avatar>) {
        if self.draft.as_ref() == draft { return }
        self.draft = draft.cloned();
        self.invalidate();
        self.due = draft.map(|_| std::time::Instant::now() + std::time::Duration::from_millis(350));
        self.loading = draft.is_some();
    }
    pub fn refresh(&mut self, ctx: &egui::Context) {
        self.generation += 1;
        self.due = None;
        self.requested = true; self.loading = false; self.error = None;
        let Some(user) = self.user else { return };
        if self.offline { self.error = Some("Offline".into()); return }
        let Some(session) = self.session.clone() else {
            self.error = Some("Log in to view this avatar in 3D.".into()); return;
        };
        self.loading = true;
        let (generation, tx, ctx) = (self.generation, self.tx.clone(), ctx.clone());
        let draft = self.draft.clone();
        std::thread::spawn(move || {
            let result = avatar_model::load(&session, user, draft.as_ref());
            let _ = tx.send((generation, result));
            ctx.request_repaint();
        });
    }
    pub fn invalidate(&mut self) {
        self.generation += 1; self.revision += 1;
        self.requested = false; self.loading = false; self.error = None; self.scene = None;
        self.image = None; self.due = None;
    }
    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((generation, result)) = self.rx.try_recv() {
            if generation != self.generation { continue }
            self.loading = false;
            match result {
                Ok(preview) => {
                    self.scene = Some(preview.scene);
                    self.image = preview.image.map(|image| ctx.load_texture("avatar-draft", image, egui::TextureOptions::LINEAR));
                    self.revision += 1;
                    self.error = None;
                }
                Err(error) => { crate::diagnostics::event("avatar3d", &error); self.error = Some(error); }
            }
            ctx.request_repaint();
        }
    }
    pub fn reset_camera(&mut self) { self.camera = Camera::default(); }
    pub fn show(&mut self, ui: &mut egui::Ui, size: Vec2) {
        if !self.requested && self.user.is_some() {
            let now = std::time::Instant::now();
            let due = self.due.unwrap_or(now);
            if due <= now { self.refresh(ui.ctx()); }
            if due > now { ui.ctx().request_repaint_after(due - now); }
        }
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
        ui.painter().rect_filled(rect, 8.0, style::colors(ui.ctx()).hover);
        if self.three_dimensional {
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
        }
        if self.three_dimensional && let Some(gpu) = &mut self.gpu {
            if gpu.revision != self.revision { gpu.upload(self.scene.as_ref(), self.revision); }
            let ppp = ui.ctx().pixels_per_point();
            let size = [(rect.width() * ppp).round().clamp(1.0, 2048.0) as u32, (rect.height() * ppp).round().clamp(1.0, 2048.0) as u32];
            let texture = gpu.render(size, &self.camera);
            egui::Image::new((texture, rect.size())).corner_radius(8.0).paint_at(ui, rect);
        }
        if !self.three_dimensional && let Some(image) = &self.image {
            let target = Rect::from_center_size(rect.center() - Vec2::new(0.0, 12.0), Vec2::splat(rect.width().min(rect.height())));
            egui::Image::new(image).paint_at(ui, target);
        }
        if self.loading {
            egui::Spinner::new().paint_at(ui, Rect::from_center_size(rect.center(), Vec2::splat(28.0)));
        }
        if let Some(error) = &self.error {
            let painter = ui.painter().with_clip_rect(rect.shrink(16.0));
            let color = style::colors(ui.ctx()).muted;
            let text = painter.layout(error.clone(), egui::FontId::proportional(12.0), color, rect.width() - 32.0);
            painter.galley(egui::pos2(rect.left() + 16.0, rect.bottom() - 16.0 - text.size().y), text, color);
        }
        if self.gpu.is_none() && self.three_dimensional {
            style::icon(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(64.0)), "avatar", style::colors(ui.ctx()).muted);
        }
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
        viewer.tx.send((old, Ok(avatar_model::Preview { scene: Scene::mannequin(), image: None }))).unwrap();
        viewer.poll(&ctx);
        assert!(viewer.scene.is_none());
        viewer.refresh(&ctx);
        assert!(!viewer.loading);
        assert_eq!(viewer.error.as_deref(), Some("Offline"));
        viewer.sync_user(None, None);
        assert!(viewer.scene.is_some());
        assert!(viewer.error.is_none());
    }

    #[test]
    fn draft_previews_drop_old_images_and_reject_superseded_models_without_resetting_the_camera() {
        let ctx = egui::Context::default();
        let mut viewer = Viewer::new(true);
        let (mut draft, _) = crate::avatar_api::tests::fixture();
        viewer.sync_user(Some(7), None);
        viewer.camera.yaw = 0.7;
        viewer.sync_draft(Some(&draft));
        assert!(viewer.previewing() && viewer.loading && !viewer.requested);
        assert!(viewer.scene.is_none() && viewer.image.is_none() && viewer.due.is_some());
        let first = viewer.generation;
        let due = viewer.due;
        viewer.sync_draft(Some(&draft));
        assert_eq!(viewer.generation, first);
        assert_eq!(viewer.due, due);
        viewer.tx.send((first, Ok(avatar_model::Preview {
            scene: Scene::mannequin(), image: Some(egui::ColorImage::filled([2, 2], egui::Color32::RED)),
        }))).unwrap();
        viewer.poll(&ctx);
        assert!(viewer.scene.is_some() && viewer.image.is_some() && !viewer.loading);
        draft.scales.insert("height".into(), 0.95);
        viewer.sync_draft(Some(&draft));
        assert!(viewer.scene.is_none() && viewer.image.is_none());
        assert_eq!(viewer.camera.yaw, 0.7);
        viewer.tx.send((first, Err("superseded preview".into()))).unwrap();
        viewer.tx.send((first, Ok(avatar_model::Preview { scene: Scene::mannequin(), image: None }))).unwrap();
        viewer.poll(&ctx);
        assert!(viewer.scene.is_none() && viewer.error.is_none() && viewer.loading);
        let second = viewer.generation;
        viewer.sync_draft(None);
        assert!(!viewer.previewing() && !viewer.loading && viewer.due.is_none());
        viewer.tx.send((second, Err("discarded preview".into()))).unwrap();
        viewer.poll(&ctx);
        assert!(viewer.image.is_none() && viewer.scene.is_none() && viewer.error.is_none());
        viewer.sync_draft(Some(&draft));
        let old_actor = viewer.generation;
        viewer.sync_user(Some(8), None);
        viewer.tx.send((old_actor, Ok(avatar_model::Preview { scene: Scene::mannequin(), image: None }))).unwrap();
        viewer.poll(&ctx);
        assert!(!viewer.previewing());
        assert!(viewer.image.is_none() && viewer.scene.is_none() && viewer.error.is_none());
        let session = crate::profile::tests::test_session();
        viewer.sync_user(Some(session.profile.id), Some(session.clone()));
        viewer.sync_draft(Some(&draft));
        let old_session = viewer.generation;
        viewer.sync_user(Some(session.profile.id), Some(crate::profile::tests::test_session()));
        viewer.tx.send((old_session, Err("replaced session preview".into()))).unwrap();
        viewer.poll(&ctx);
        assert!(!viewer.previewing() && viewer.image.is_none() && viewer.scene.is_none() && viewer.error.is_none());
        viewer.sync_user(None, None);
        assert!(viewer.scene.is_some() && viewer.image.is_none() && !viewer.previewing());
    }

    #[test]
    fn preview_loading_and_error_paint_do_not_move_the_controls_below_the_viewport() {
        let ctx = egui::Context::default();
        style::install(&ctx);
        let mut viewer = Viewer::new(true);
        viewer.image = Some(ctx.load_texture("draft-geometry", egui::ColorImage::filled([2, 2], egui::Color32::RED), egui::TextureOptions::LINEAR));
        let positions: Vec<_> = [false, true].into_iter().flat_map(|three_dimensional| {
            [0, 1, 2].into_iter().map(move |state| (three_dimensional, state))
        }).map(|(three_dimensional, state)| {
            viewer.three_dimensional = three_dimensional;
            viewer.loading = state == 1;
            viewer.error = (state == 2).then(|| "Roblox could not generate this avatar. Use Refresh to try again.".into());
            let mut position = None;
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                viewer.show(ui, Vec2::new(300.0, 400.0));
                position = Some(ui.button("Reset view").rect.top());
            });
            if !three_dimensional {
                assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Rect(rect)
                    if rect.brush.as_ref().is_some_and(|brush| brush.fill_texture_id == viewer.image.as_ref().unwrap().id())
                        && rect.rect.size() == Vec2::splat(300.0))));
            }
            output.textures_delta.clear();
            position.unwrap()
        }).collect();
        assert!(positions.iter().all(|position| *position == positions[0]), "Viewport state moved the controls: {positions:?}");
    }
}
