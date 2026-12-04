use std::sync::{Arc, mpsc::{self, Receiver, Sender}};
use std::time::{Duration, Instant};
use std::collections::{BTreeMap, HashMap, HashSet};

use eframe::egui_wgpu::RenderState;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::account::{Result, RobloxSession};
use crate::avatar_photo_assets::{self, Animation};
use crate::avatar_photo_scene::{Cutout, Scene};
use crate::{avatar_api, style};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Camera {
    field_of_view_deg: f32,
    y_rot_deg: f32,
    distance_scale: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self { field_of_view_deg: 30.0, y_rot_deg: 0.0, distance_scale: 1.0 }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Customization {
    thumbnail_type: u8,
    emote_asset_id: u64,
    camera: Camera,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Configuration {
    emote: u64,
    camera: Camera,
}

impl Configuration {
    fn customizations(&self) -> Vec<Customization> {
        vec![
            Customization { thumbnail_type: 1, emote_asset_id: self.emote, camera: self.camera },
            Customization { thumbnail_type: 2, emote_asset_id: self.emote,
                camera: Camera { distance_scale: 1.0, ..self.camera } },
        ]
    }

    fn body(&self) -> Value {
        json!({"updateTypes":["UpdateThumbnailCustomizations"],
            "avatarDefinition":{"updateAvatarConfig":{"thumbnailCustomizationModels":self.customizations()}}})
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Settings {
    avatar_thumbnail_customizations: Vec<CustomizationResponse>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CustomizationResponse {
    thumbnail_type: u8,
    emote_asset_id: Option<u64>,
    camera: Option<CameraResponse>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CameraResponse {
    field_of_view_deg: Option<f32>,
    y_rot_deg: Option<f32>,
    distance_scale: Option<f32>,
}

impl Settings {
    fn customizations(self) -> Result<Vec<Customization>> {
        let mut customizations = self.avatar_thumbnail_customizations.into_iter()
            .filter(|item| item.thumbnail_type != 0)
            .map(|item| {
                let camera = item.camera.unwrap_or_default();
                let camera = Camera {
                    field_of_view_deg: camera.field_of_view_deg.filter(|value| *value > 0.0).unwrap_or(30.0),
                    y_rot_deg: camera.y_rot_deg.unwrap_or(0.0),
                    distance_scale: camera.distance_scale.filter(|value| *value != -1.0).unwrap_or(1.0),
                };
                if !(1..=2).contains(&item.thumbnail_type) || !(0.0..180.0).contains(&camera.field_of_view_deg)
                    || camera.field_of_view_deg == 0.0 || !camera.y_rot_deg.is_finite()
                    || !camera.distance_scale.is_finite() || camera.distance_scale <= 0.0 {
                    return Err("Roblox returned invalid profile photo settings.".into());
                }
                Ok(Customization { thumbnail_type: item.thumbnail_type, emote_asset_id: item.emote_asset_id.unwrap_or(0), camera })
            }).collect::<Result<Vec<_>>>()?;
        customizations.sort_by_key(|item| item.thumbnail_type);
        if customizations.windows(2).any(|pair| pair[0].thumbnail_type == pair[1].thumbnail_type) {
            return Err("Roblox returned invalid profile photo settings.".into());
        }
        Ok(customizations)
    }
}

fn read(session: &RobloxSession) -> Result<Vec<Customization>> {
    session.get::<Settings>(&format!("{}/v1/avatar/thumbnail-customizations", avatar_api::BASE))?.customizations()
}

#[derive(Deserialize)]
struct Update {
    success: bool,
    validation: Option<Validation>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Validation { invalid_thumbnail_customizations: Vec<Value> }

impl Update {
    fn accepted(self) -> Result<()> {
        if !self.success || self.validation.is_some_and(|validation| !validation.invalid_thumbnail_customizations.is_empty()) {
            return Err("Roblox did not accept this profile photo. Reload and try again.".into());
        }
        Ok(())
    }
}

enum Event {
    Loaded(Result<(Box<Scene>, Vec<Customization>)>),
    Animation(u64, Result<Option<Animation>>),
    Saved(Result<()>, Result<Vec<Customization>>),
    Owned(bool, Result<avatar_api::InventoryPage>),
    Images(Result<Vec<(avatar_api::ImageKey, egui::ColorImage)>>),
}

#[derive(Default)]
struct Library {
    generation: u64,
    assets: Vec<avatar_api::Asset>,
    cursor: Option<String>,
    loading: bool,
    more: bool,
    error: Option<String>,
    textures: HashMap<avatar_api::ImageKey, egui::TextureHandle>,
    attempted: HashSet<avatar_api::ImageKey>,
    images_loading: bool,
    image_error: Option<String>,
}

pub(super) struct Photo {
    session: Arc<RobloxSession>,
    tx: Sender<(u64, Event)>,
    rx: Receiver<(u64, Event)>,
    revision: u64,
    scene: Option<Box<Scene>>,
    gpu: Option<Gpu>,
    saved: Option<Vec<Customization>>,
    library: Library,
    gestures: Gestures,
    baseline: Configuration,
    draft: Configuration,
    preview_emote: u64,
    loading: bool,
    posing: bool,
    saving: bool,
    error: Option<String>,
    confirm_discard: bool,
    saved_notice: bool,
}

impl Photo {
    pub fn new(ctx: &egui::Context, session: Arc<RobloxSession>) -> Self {
        let (tx, rx) = mpsc::channel();
        let mut photo = Self { session, tx, rx, revision: 0, scene: None, gpu: None, saved: None,
            library: Library::default(),
            gestures: Gestures::default(),
            baseline: Configuration::default(), draft: Configuration::default(), preview_emote: 0,
            loading: false, posing: false, saving: false, error: None, confirm_discard: false, saved_notice: false };
        photo.reload(ctx);
        photo
    }

    pub fn same_session(&self, session: Option<&Arc<RobloxSession>>) -> bool {
        session.is_some_and(|session| Arc::ptr_eq(session, &self.session))
    }

    fn dirty(&self) -> bool { self.draft != self.baseline }

    fn reload(&mut self, ctx: &egui::Context) {
        self.revision += 1;
        self.loading = true;
        self.gestures = Gestures::default();
        self.posing = false;
        self.error = None;
        self.saved_notice = false;
        self.library.generation = self.revision;
        self.library.images_loading = false;
        self.library.image_error = None;
        self.library.attempted.clear();
        self.load_owned(ctx, false);
        let (session, tx, revision, ctx) = (self.session.clone(), self.tx.clone(), self.revision, ctx.clone());
        std::thread::spawn(move || {
            let result = read(&session).and_then(|settings| {
                Scene::new(avatar_photo_assets::prepare(&session)?).map(|scene| (Box::new(scene), settings))
            });
            let _ = tx.send((revision, Event::Loaded(result)));
            ctx.request_repaint();
        });
    }

    fn load_owned(&mut self, ctx: &egui::Context, more: bool) {
        self.library.loading = true;
        self.library.more = more;
        self.library.error = None;
        let cursor = more.then(|| self.library.cursor.clone()).flatten();
        let (session, tx, generation, ctx) = (self.session.clone(), self.tx.clone(), self.library.generation, ctx.clone());
        std::thread::spawn(move || {
            let result = avatar_api::inventory(&session, 61, "Emotes", cursor.as_deref());
            let _ = tx.send((generation, Event::Owned(more, result)));
            ctx.request_repaint();
        });
    }

    fn fetch_images(&mut self, ctx: &egui::Context) {
        if self.library.images_loading { return; }
        let keys = self.library.assets.iter().map(|asset| avatar_api::ImageKey::Asset(asset.id))
            .filter(|key| !self.library.textures.contains_key(key) && !self.library.attempted.contains(key)).collect::<Vec<_>>();
        if keys.is_empty() { return; }
        self.library.attempted.extend(keys.iter().copied());
        self.library.images_loading = true;
        self.library.image_error = None;
        let (tx, generation, ctx) = (self.tx.clone(), self.library.generation, ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send((generation, Event::Images(avatar_api::thumbnails(&keys))));
            ctx.request_repaint();
        });
    }

    fn choose_emote(&mut self, ctx: &egui::Context, id: u64) {
        self.revision += 1;
        self.posing = true;
        self.error = None;
        self.saved_notice = false;
        if id == 0 || !self.scene.as_ref().unwrap().avatar.r15 {
            let _ = self.tx.send((self.revision, Event::Animation(id, Ok(None))));
            ctx.request_repaint();
            return;
        }
        let (session, tx, revision, ctx) = (self.session.clone(), self.tx.clone(), self.revision, ctx.clone());
        std::thread::spawn(move || {
            let animation = avatar_photo_assets::animation(&session, id).map(Some);
            let _ = tx.send((revision, Event::Animation(id, animation)));
            ctx.request_repaint();
        });
    }

    fn save(&mut self, ctx: &egui::Context) {
        self.saving = true;
        self.error = None;
        self.saved_notice = false;
        let (session, tx, revision, config, ctx) = (self.session.clone(), self.tx.clone(), self.revision, self.draft.clone(), ctx.clone());
        std::thread::spawn(move || {
            let endpoint = format!("{}/v4/avatar", avatar_api::BASE);
            let result = session.patch(&endpoint, &config.body())
                .and_then(|value| crate::diagnostics::decode::<Update>(value, &endpoint))
                .and_then(Update::accepted);
            let current = read(&session);
            let _ = tx.send((revision, Event::Saved(result, current)));
            ctx.request_repaint();
        });
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((revision, event)) = self.rx.try_recv() {
            let current = match &event { Event::Owned(..) | Event::Images(..) => self.library.generation, _ => self.revision };
            if revision != current { continue; }
            match event {
                Event::Loaded(result) => {
                    self.loading = false;
                    match result {
                        Ok((scene, settings)) => {
                            let retained_draft = self.scene.as_ref().map(|_| self.draft.clone());
                            let closeup = settings.iter().find(|item| item.thumbnail_type == 1);
                            self.baseline = closeup.map(|item| Configuration { emote: item.emote_asset_id, camera: item.camera }).unwrap_or_default();
                            self.draft = retained_draft.unwrap_or_else(|| self.baseline.clone());
                            self.saved = Some(settings);
                            self.scene = Some(scene);
                            self.preview_emote = 0;
                            self.gpu = None;
                            if self.draft.emote != 0 { self.choose_emote(ctx, self.draft.emote); }
                        }
                        Err(error) => self.error = Some(error),
                    }
                }
                Event::Animation(id, result) => {
                    self.posing = false;
                    match result {
                        Ok(animation) => {
                            self.scene.as_mut().unwrap().pose(animation.as_ref());
                            self.preview_emote = id;
                            self.draft.emote = id;
                            if let Some(gpu) = &mut self.gpu { gpu.changed = Instant::now(); }
                        }
                        Err(error) => self.error = Some(error),
                    }
                }
                Event::Saved(result, current) => self.received_save(result, current),
                Event::Owned(more, result) => {
                    self.library.loading = false;
                    match result {
                        Ok(page) => {
                            if !more { self.library.assets.clear(); }
                            for asset in page.assets {
                                if let Some(existing) = self.library.assets.iter_mut().find(|existing| existing.id == asset.id) {
                                    *existing = asset;
                                    continue;
                                }
                                self.library.assets.push(asset);
                            }
                            self.library.cursor = page.cursor;
                            self.library.error = None;
                            self.fetch_images(ctx);
                        }
                        Err(error) => self.library.error = Some(error),
                    }
                }
                Event::Images(result) => {
                    self.library.images_loading = false;
                    match result {
                        Ok(images) => {
                            for (key, image) in images {
                                self.library.textures.insert(key, ctx.load_texture(format!("photo-emote-{key:?}"), image, Default::default()));
                            }
                        }
                        Err(error) => self.library.image_error = Some(error),
                    }
                    self.fetch_images(ctx);
                }
            }
        }
    }

    fn received_save(&mut self, result: Result<()>, current: Result<Vec<Customization>>) {
        self.saving = false;
        let settings = match current {
            Ok(settings) => settings,
            Err(error) => {
                self.saved = None;
                self.error = Some(format!("Could not verify the profile photo: {error} Reload before saving again."));
                return;
            }
        };
        self.saved = Some(settings.clone());
        if let Err(error) = result { self.error = Some(error); return; }
        if settings != self.draft.customizations() {
            self.error = Some("Roblox has not confirmed this profile photo. Reload and try again.".into());
            return;
        }
        self.baseline = self.draft.clone();
        self.error = None;
        self.saved_notice = true;
    }

    pub fn install_gpu(&mut self, state: &RenderState) {
        if self.scene.is_some() && self.gpu.is_none() && !self.loading { self.gpu = Some(Gpu::new(state.clone())); }
    }

    pub fn back(&mut self) -> bool {
        if self.saving { return false; }
        if self.confirm_discard { self.confirm_discard = false; return false; }
        if self.dirty() { self.confirm_discard = true; return false; }
        true
    }

    pub fn take_saved_notice(&mut self) -> bool { std::mem::take(&mut self.saved_notice) }

    pub fn show(&mut self, ui: &mut egui::Ui) -> bool {
        let before_camera = self.draft.camera;
        let layout = Layout::new(ui.available_size());
        let origin = ui.cursor().min;
        let preview_rect = egui::Rect::from_min_size(origin, layout.preview_size);
        let mut preview_ui = ui.new_child(egui::UiBuilder::new().id_salt("photo-preview").max_rect(preview_rect));
        preview_ui.set_clip_rect(egui::Rect::from_min_size(origin, egui::vec2(layout.preview_size.x, layout.visible_height)));
        let (field_of_view, scale) = match self.scene.is_some() && !self.loading {
            true => self.preview(&mut preview_ui, &layout),
            false => {
                if self.loading {
                    egui::Spinner::new().paint_at(&preview_ui, egui::Rect::from_center_size(
                        origin + egui::vec2(layout.preview_size.x / 2.0, layout.cutout_top + layout.diameter / 2.0), egui::Vec2::splat(32.0)));
                }
                (30.0, 1.0)
            }
        };
        let controls_rect = match layout.split {
            true => egui::Rect::from_min_max(origin + egui::vec2(layout.preview_size.x + 24.0, 12.0), origin + layout.size - egui::vec2(24.0, 12.0)),
            false => egui::Rect::from_min_max(origin + egui::vec2(24.0, layout.visible_height + 12.0), origin + layout.size - egui::vec2(24.0, 12.0)),
        };
        let mut controls_ui = ui.new_child(egui::UiBuilder::new().id_salt("photo-controls").max_rect(controls_rect));
        egui::ScrollArea::vertical().id_salt("photo-controls-scroll").show(&mut controls_ui, |ui| {
            self.controls(ui, field_of_view, scale);
        });
        let back_rect = egui::Rect::from_min_size(origin + egui::vec2(12.0, 12.0), egui::vec2(76.0, 36.0));
        let mut back_ui = ui.new_child(egui::UiBuilder::new().id_salt("photo-back").max_rect(back_rect));
        let mut close = back_ui.add_enabled(!self.saving, egui::Button::new("‹ Back")).clicked() && self.back();
        if self.confirm_discard {
            let modal = egui::Modal::new(ui.id().with("discard-photo")).show(ui.ctx(), |ui| {
                ui.label(style::bold("Discard changes?", 22.0));
                ui.label("Your profile picture has not been saved.");
                ui.horizontal(|ui| {
                    if ui.button("Discard").clicked() { close = true; self.confirm_discard = false; }
                    if ui.button("Keep editing").clicked() { self.confirm_discard = false; }
                });
            });
            if modal.should_close() { self.confirm_discard = false; }
        }
        if before_camera != self.draft.camera { ui.ctx().request_repaint(); }
        if self.loading || self.posing || self.saving || self.gpu.as_ref().is_some_and(|gpu| !gpu.ready) {
            ui.ctx().request_repaint_after(Duration::from_millis(50));
        }
        close
    }

    fn preview(&mut self, ui: &mut egui::Ui, layout: &Layout) -> (f32, f32) {
        let enabled = !self.saving && self.saved.is_some() && !self.posing && !self.confirm_discard;
        if !enabled { self.gestures = Gestures::default(); }
        let multi_touch = ui.ctx().input(|input| input.multi_touch().is_some_and(|touch| touch.num_touches >= 2));
        let (rect, response) = ui.allocate_exact_size(layout.preview_size, match enabled && !multi_touch { true => egui::Sense::drag(), false => egui::Sense::hover() });
        let cutout = Cutout { viewport_height: layout.preview_size.y, top: layout.cutout_top, diameter: layout.diameter };
        let scene = self.scene.as_mut().unwrap();
        let natural = scene.closeup(&cutout, 1.0, self.draft.camera.y_rot_deg);
        let scale = self.draft.camera.distance_scale * (natural.cutout_field_of_view_deg.to_radians() / 2.0).tan()
            / (self.draft.camera.field_of_view_deg.to_radians() / 2.0).tan();
        let framing = scene.closeup(&cutout, scale, self.draft.camera.y_rot_deg);
        if let Some(gpu) = &mut self.gpu {
            match gpu.render(scene, &framing, rect.size(), ui.ctx().pixels_per_point()) {
                Ok(Some(texture)) if !self.posing => {
                    ui.painter().image(texture, rect, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                }
                Ok(_) => { egui::Spinner::new().paint_at(ui, egui::Rect::from_center_size(
                    rect.min + egui::vec2(rect.width() / 2.0, layout.cutout_top + layout.diameter / 2.0), egui::Vec2::splat(32.0))); }
                Err(error) => { self.error = Some(error); }
            }
        }
        let center = rect.min + egui::vec2(rect.width() / 2.0, layout.cutout_top + layout.diameter / 2.0);
        let mut mask = egui::Mesh::default();
        for segment in 0..=128 {
            let direction = egui::Vec2::angled(segment as f32 * std::f32::consts::TAU / 128.0);
            mask.colored_vertex(center + direction * layout.diameter * 0.993_164_06 / 2.0, style::colors(ui.ctx()).background);
            mask.colored_vertex(center + direction * rect.size().max_elem() * 2.0, style::colors(ui.ctx()).background);
            if segment > 0 {
                let index = segment * 2;
                mask.add_triangle(index - 2, index - 1, index);
                mask.add_triangle(index, index - 1, index + 1);
            }
        }
        ui.painter().add(egui::Shape::mesh(mask));
        let drag_origin = response.id.with("yaw-origin");
        if enabled && response.drag_started() {
            ui.data_mut(|data| data.insert_temp(drag_origin, self.draft.camera.y_rot_deg));
        }
        if enabled && let Some(delta) = response.total_drag_delta() {
            let initial_yaw = ui.data(|data| data.get_temp::<f32>(drag_origin)).unwrap();
            self.draft.camera.y_rot_deg = (initial_yaw - delta.x * 3.0).clamp(-60.0, 60.0);
        }
        if enabled {
            let (gesture, factor) = self.gestures.read(ui, rect.intersect(ui.clip_rect()), response.hovered());
            if gesture != 0.0 || factor != 1.0 {
                self.draft.camera.field_of_view_deg = natural.cutout_field_of_view_deg;
                self.draft.camera.distance_scale = zoom_distance((zoom_slider(scale / factor) + gesture * 2.0).clamp(-20.0, 20.0));
            }
        }
        (natural.cutout_field_of_view_deg, scale)
    }

    fn controls(&mut self, ui: &mut egui::Ui, field_of_view: f32, scale: f32) {
        ui.label(style::bold("Edit Profile Picture", 24.0));
        ui.add_space(16.0);
        if let Some(error) = &self.error { ui.colored_label(ui.visuals().error_fg_color, error); }
        if self.loading { ui.label("Loading avatar…"); return; }
        if self.scene.is_none() {
            if ui.button("Retry").clicked() { self.reload(ui.ctx()); }
            return;
        }
        let enabled = !self.saving && self.saved.is_some() && !self.posing && !self.confirm_discard;
        ui.add_enabled_ui(enabled, |ui| {
            let mut slider = zoom_slider(scale);
            if ui.add(egui::Slider::new(&mut slider, -20.0..=20.0).text("Zoom")).changed() {
                self.draft.camera.field_of_view_deg = field_of_view;
                self.draft.camera.distance_scale = zoom_distance(slider);
            }
            ui.add(egui::Slider::new(&mut self.draft.camera.y_rot_deg, -60.0..=60.0).text("Rotate"));
        });
        ui.add_space(16.0);
        let mut selected = None;
        if ui.add_enabled(enabled, egui::Button::new("Default").selected(self.preview_emote == 0)).clicked() { selected = Some(0); }
        ui.add_space(12.0);
        ui.add_enabled_ui(enabled && !self.library.loading, |ui| {
            ui.horizontal_wrapped(|ui| {
                for asset in &self.library.assets {
                    let response = crate::avatar_ui::item_card(ui, &asset.name,
                        self.library.textures.get(&avatar_api::ImageKey::Asset(asset.id)), self.preview_emote == asset.id, 96.0);
                    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), &asset.name));
                    if response.clicked() { selected = Some(asset.id); }
                }
            });
        });
        if self.library.loading { ui.spinner(); }
        if let Some(error) = &self.library.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
            if ui.add_enabled(!self.library.loading, egui::Button::new("Retry emotes")).clicked() { self.load_owned(ui.ctx(), self.library.more); }
        }
        if self.library.error.is_none() && self.library.cursor.is_some()
            && ui.add_enabled(!self.library.loading, egui::Button::new("Load more emotes")).clicked() { self.load_owned(ui.ctx(), true); }
        if self.library.error.is_none() && !self.library.loading && self.library.assets.is_empty() { ui.label("You don't have any emotes yet."); }
        if let Some(error) = &self.library.image_error { ui.colored_label(ui.visuals().error_fg_color, error); }
        let missing_images = self.library.assets.iter().any(|asset| !self.library.textures.contains_key(&avatar_api::ImageKey::Asset(asset.id)));
        if self.library.images_loading { ui.spinner(); }
        if !self.library.images_loading && missing_images && ui.button("Retry emote images").clicked() {
            self.library.attempted.clear();
            self.fetch_images(ui.ctx());
        }
        if let Some(id) = selected { self.choose_emote(ui.ctx(), id); }
        ui.add_space(16.0);
        ui.horizontal_wrapped(|ui| {
            let ready = self.gpu.as_ref().is_some_and(|gpu| gpu.ready);
            if ui.add_enabled(enabled && ready && self.preview_emote == self.draft.emote && self.dirty(), egui::Button::new("Save").fill(style::BLUE)).clicked() { self.save(ui.ctx()); }
            if ui.add_enabled(enabled, egui::Button::new("Reset camera")).clicked() { self.draft.camera = self.baseline.camera; }
            if ui.add_enabled(!self.saving && !self.posing, egui::Button::new("Reload")).clicked() { self.reload(ui.ctx()); }
            if self.saving { ui.spinner(); ui.label("Saving…"); }
            if self.dirty() { ui.label("Unsaved changes"); }
        });
    }
}

fn zoom_slider(distance: f32) -> f32 {
    (1.0 - ((distance.clamp(0.5, 2.5) - 0.5) / 0.5).sqrt()) * 20.0
}

fn zoom_distance(slider: f32) -> f32 {
    0.5 * (1.0 - slider / 20.0).powi(2) + 0.5
}

#[derive(Default)]
struct Gestures {
    touches: BTreeMap<(egui::TouchDeviceId, egui::TouchId), egui::Pos2>,
    span: Option<f32>,
}

impl Gestures {
    fn read(&mut self, ui: &egui::Ui, rect: egui::Rect, hovered: bool) -> (f32, f32) {
        let line_speed = ui.ctx().options(|options| options.input_options.line_scroll_speed);
        let (wheel, factor) = ui.ctx().input_mut(|input| {
            let mut wheel = 0.0;
            let mut factor = 1.0;
            for event in std::mem::take(&mut input.events) {
                match event {
                    egui::Event::Touch { device_id, id, phase, pos, .. } => {
                        let key = (device_id, id);
                        let tracked = self.touches.contains_key(&key);
                        match phase {
                            egui::TouchPhase::Start if rect.contains(pos) => { self.touches.insert(key, pos); continue; }
                            egui::TouchPhase::Move if tracked => { self.touches.insert(key, pos); continue; }
                            egui::TouchPhase::End | egui::TouchPhase::Cancel if tracked => { self.touches.remove(&key); continue; }
                            _ => {},
                        }
                    }
                    egui::Event::MouseWheel { unit, delta, .. } if hovered => {
                        wheel += match unit {
                            egui::MouseWheelUnit::Line => delta.y,
                            egui::MouseWheelUnit::Point => delta.y / line_speed,
                            egui::MouseWheelUnit::Page => delta.y * rect.height() / line_speed,
                        };
                        continue;
                    }
                    egui::Event::Zoom(zoom) if hovered => { factor *= zoom; continue; }
                    _ => {},
                }
                input.events.push(event);
            }
            if hovered { input.smooth_scroll_delta = egui::Vec2::ZERO; }
            (wheel, factor)
        });
        let mut positions = self.touches.values();
        let span = positions.next().zip(positions.next()).map(|(first, second)| first.distance(*second));
        let pinch = match (self.span, span) { (Some(before), Some(after)) => after - before, _ => 0.0 };
        self.span = span;
        (wheel + pinch * 0.05, factor)
    }
}

struct Layout {
    size: egui::Vec2,
    split: bool,
    preview_size: egui::Vec2,
    visible_height: f32,
    cutout_top: f32,
    diameter: f32,
}

impl Layout {
    fn new(size: egui::Vec2) -> Self {
        let split = size.x > size.y;
        let controls_width = match split { true => (size.x * 0.6).round(), false => 0.0 };
        let preview_size = egui::vec2(size.x - controls_width, size.y);
        let diameter = (preview_size.x * (2.0 / 3.0)).min(size.y * 0.375).round();
        let cutout_top = match split { true => 72.0, false => 36.0 };
        let visible_height = match split { true => size.y, false => cutout_top + diameter + 36.0 };
        Self { size, split, preview_size, visible_height, cutout_top, diameter }
    }
}

struct Gpu {
    game: rustudio_player::game::Game,
    changed: Instant,
    ready: bool,
}

impl Gpu {
    fn new(state: RenderState) -> Self {
        Self { game: rustudio_player::game::Game::new(Some(state)), changed: Instant::now(), ready: false }
    }

    fn render(&mut self, scene: &mut Scene, framing: &crate::avatar_photo_scene::Framing, size: egui::Vec2, pixels_per_point: f32) -> Result<Option<egui::TextureId>> {
        std::mem::swap(&mut self.game.doc, &mut scene.avatar.doc);
        self.game.scene.sync(&mut self.game.doc);
        self.game.poll_assets();
        self.game.sync_draws();
        let required_meshes = self.game.scene.parts.iter()
            .filter(|part| part.draw.alpha > 0.0001 && part.mesh_asset.is_some()).count();
        self.ready = self.game.draw_cache.waiting.is_empty() && !self.game.assets.busy() && required_meshes > 0
            && self.game.draw_stats[0] >= required_meshes;
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        self.game.cam.pos = framing.camera.pos;
        self.game.cam.focus = framing.focus;
        self.game.cam.set_rotation(framing.camera.rot);
        self.game.cam.fov_deg = framing.field_of_view_deg;
        let (globals, postfx, lights, _, sun_cascades) = self.game.frame_lighting(rect);
        let state = self.game.render_state.as_ref().unwrap();
        let texture = self.game.renderer.as_mut().unwrap().render(state,
            [(size.x * pixels_per_point).round() as u32, (size.y * pixels_per_point).round() as u32],
            &rustudio_render::render::Frame { globals, postfx, quality: None,
                cull_view_proj: self.game.cam.view_proj(rect), fov_y: framing.field_of_view_deg.to_radians(),
                lights: &lights, shadows: false, sun_cascades, overlay: &[], lines: &[], sky: false,
                water: Default::default(), clouds: None, probe: None });
        std::mem::swap(&mut self.game.doc, &mut scene.avatar.doc);
        self.ready = self.ready && texture.is_some();
        let failed_texture = self.game.scene.parts.iter().filter(|part| part.draw.alpha > 0.0001).any(|part| {
            part.texture_id.iter()
                .chain(part.clothing.iter().flat_map(|(_, shirt, pants)| shirt.iter().chain(pants.iter())))
                .chain(part.decals.iter().filter(|decal| !decal.base_surface && decal.transparency < 1.0).map(|decal| &decal.id))
                .any(|id| self.game.textures.failed(id))
        });
        if failed_texture {
            self.ready = false;
            return Err("The avatar preview could not load its textures. Reload and try again.".into());
        }
        if !self.ready && self.changed.elapsed() > Duration::from_secs(45) {
            return Err("The avatar preview could not finish loading. Reload and try again.".into());
        }
        Ok(texture.filter(|_| self.ready))
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        if let Some(id) = self.game.renderer.as_mut().and_then(|renderer| renderer.texture_id.take()) {
            self.game.render_state.as_ref().unwrap().renderer.write().free_texture(&id);
        }
        for part in &self.game.scene.parts { rustudio_render::skin::forget_part(part.r); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn photo() -> Photo {
        let (tx, rx) = mpsc::channel();
        Photo {
            session: crate::profile::tests::test_session(), tx, rx, revision: 0,
            scene: None, gpu: None, saved: Some(Vec::new()), baseline: Configuration::default(),
            library: Library::default(),
            gestures: Gestures::default(),
            draft: Configuration::default(), preview_emote: 0, loading: false, posing: false,
            saving: false, error: None, confirm_discard: false, saved_notice: false,
        }
    }

    #[test]
    fn photo_layout_uses_original_orientation_panes_and_cutout_geometry() {
        let landscape = Layout::new(egui::vec2(1440.0, 1000.0));
        assert!(landscape.split);
        assert_eq!(landscape.preview_size, egui::vec2(576.0, 1000.0));
        assert_eq!((landscape.diameter, landscape.cutout_top, landscape.visible_height), (375.0, 72.0, 1000.0));
        let portrait = Layout::new(egui::vec2(700.0, 1000.0));
        assert!(!portrait.split);
        assert_eq!(portrait.preview_size, egui::vec2(700.0, 1000.0));
        assert_eq!((portrait.diameter, portrait.cutout_top, portrait.visible_height), (375.0, 36.0, 447.0));
        let narrow_landscape = Layout::new(egui::vec2(700.0, 600.0));
        assert_eq!(narrow_landscape.preview_size, egui::vec2(280.0, 600.0));
        assert_eq!(narrow_landscape.diameter, 187.0);
    }

    #[test]
    fn photo_settings_normalize_original_optional_fields_and_sentinels_at_ingress() {
        let settings = serde_json::from_value::<Settings>(json!({"avatarThumbnailCustomizations":[
            {"thumbnailType":0}, {"thumbnailType":2,"camera":null},
            {"thumbnailType":1,"emoteAssetId":0,"camera":{"fieldOfViewDeg":0,"distanceScale":-1}}
        ]})).unwrap().customizations().unwrap();
        assert_eq!(settings, Configuration::default().customizations());
        for rows in [json!([{"thumbnailType":3}]),
            json!([{"thumbnailType":1},{"thumbnailType":1}]),
            json!([{"thumbnailType":1,"camera":{"fieldOfViewDeg":180}}]),
            json!([{"thumbnailType":1,"camera":{"distanceScale":0}}])] {
            assert!(serde_json::from_value::<Settings>(json!({"avatarThumbnailCustomizations":rows}))
                .unwrap().customizations().is_err());
        }
    }

    #[test]
    fn photo_request_writes_only_both_original_thumbnail_customizations() {
        let config = Configuration { emote: 3576686446,
            camera: Camera { field_of_view_deg: 37.25, y_rot_deg: -24.0, distance_scale: 1.5 } };
        assert_eq!(config.body(), json!({"updateTypes":["UpdateThumbnailCustomizations"],
            "avatarDefinition":{"updateAvatarConfig":{"thumbnailCustomizationModels":[
                {"thumbnailType":1,"emoteAssetId":3576686446_u64,"camera":{"fieldOfViewDeg":37.25,"yRotDeg":-24.0,"distanceScale":1.5}},
                {"thumbnailType":2,"emoteAssetId":3576686446_u64,"camera":{"fieldOfViewDeg":37.25,"yRotDeg":-24.0,"distanceScale":1.0}}
            ]}}}));
        for value in [json!({"success":false}), json!({"success":true,
            "validation":{"invalidThumbnailCustomizations":[{"Error":"rejected"}]}})] {
            assert!(serde_json::from_value::<Update>(value).unwrap().accepted().is_err());
        }
        assert!(serde_json::from_value::<Update>(json!({"success":true,
            "validation":{"invalidThumbnailCustomizations":[]}})).unwrap().accepted().is_ok());
    }

    #[test]
    fn photo_reload_preserves_the_local_camera_draft() {
        let mut editor = photo();
        editor.scene = Some(Box::new(crate::avatar_photo_scene::tests::scene()));
        editor.draft.camera.y_rot_deg = 45.0;
        editor.loading = true;
        editor.tx.send((0, Event::Loaded(Ok((Box::new(crate::avatar_photo_scene::tests::scene()), Vec::new()))))).unwrap();
        editor.poll(&egui::Context::default());
        assert!(!editor.loading);
        assert!(editor.scene.is_some());
        assert_eq!(editor.draft.camera.y_rot_deg, 45.0);
        assert_eq!(editor.baseline.camera.y_rot_deg, 0.0);
        assert!(editor.dirty());
    }

    #[test]
    fn photo_drag_ignores_approach_motion_and_uses_three_degrees_per_pixel() {
        let mut editor = photo();
        editor.scene = Some(Box::new(crate::avatar_photo_scene::tests::scene()));
        let ctx = egui::Context::default();
        style::install(&ctx);
        let mut frame = |events| {
            let mut output = ctx.run_ui(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 1000.0))), events, ..Default::default() }, |ui| {
                egui::CentralPanel::default().show(ui, |ui| { editor.show(ui); });
            });
            output.textures_delta.clear();
        };
        frame(vec![egui::Event::PointerMoved(egui::pos2(900.0, 280.0))]);
        frame(vec![egui::Event::PointerMoved(egui::pos2(280.0, 280.0)), egui::Event::PointerButton {
            pos: egui::pos2(280.0, 280.0), button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default(),
        }]);
        assert_eq!(editor.draft.camera.y_rot_deg, 0.0);
        let mut output = ctx.run_ui(egui::RawInput { events: vec![egui::Event::PointerMoved(egui::pos2(265.0, 280.0))], ..Default::default() }, |ui| {
            egui::CentralPanel::default().show(ui, |ui| { editor.show(ui); });
        });
        output.textures_delta.clear();
        assert_eq!(editor.draft.camera.y_rot_deg, 45.0);
        let layout = Layout::new(egui::vec2(1424.0, 984.0));
        let framing = editor.scene.as_ref().unwrap().closeup(&Cutout { viewport_height: layout.preview_size.y, top: layout.cutout_top, diameter: layout.diameter }, 1.0, 45.0);
        let scale = editor.draft.camera.distance_scale * (framing.cutout_field_of_view_deg.to_radians() / 2.0).tan()
            / (editor.draft.camera.field_of_view_deg.to_radians() / 2.0).tan();
        let expected_zoom = zoom_slider(scale) + 2.0;
        let mut output = ctx.run_ui(egui::RawInput { events: vec![
            egui::Event::PointerButton { pos: egui::pos2(265.0, 280.0), button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() },
            egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, phase: egui::TouchPhase::Move, delta: egui::vec2(0.0, 1.0), modifiers: Default::default() }
        ], ..Default::default() }, |ui| { egui::CentralPanel::default().show(ui, |ui| { editor.show(ui); }); });
        output.textures_delta.clear();
        assert!((zoom_slider(editor.draft.camera.distance_scale) - expected_zoom).abs() < 0.0001);
    }

    #[test]
    fn photo_zoom_consumes_wheel_notches_and_real_touch_spans_without_replaying_them() {
        assert_eq!((zoom_distance(-20.0), zoom_distance(0.0), zoom_distance(20.0)), (2.5, 1.0, 0.5));
        for slider in [-20.0, -10.0, 0.0, 10.0, 20.0] { assert!((zoom_slider(zoom_distance(slider)) - slider).abs() < 0.0001); }
        let ctx = egui::Context::default();
        let mut gestures = Gestures::default();
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(300.0, 300.0));
        let mut frame = |events| {
            let mut zoom = (0.0, 1.0);
            let mut output = ctx.run_ui(egui::RawInput { events, screen_rect: Some(rect), ..Default::default() }, |ui| {
                zoom = gestures.read(ui, rect, true);
            });
            output.textures_delta.clear();
            zoom
        };
        assert_eq!(frame(vec![egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, phase: egui::TouchPhase::Move, delta: egui::vec2(0.0, 1.0), modifiers: Default::default() }]), (1.0, 1.0));
        assert_eq!(frame(Vec::new()), (0.0, 1.0));
        let touch = |id, phase, x| egui::Event::Touch { device_id: egui::TouchDeviceId(1), id: egui::TouchId(id), phase, pos: egui::pos2(x, 100.0), force: None };
        assert_eq!(frame(vec![touch(1, egui::TouchPhase::Start, 100.0), touch(2, egui::TouchPhase::Start, 200.0)]), (0.0, 1.0));
        assert_eq!(frame(vec![touch(2, egui::TouchPhase::Move, 210.0)]), (0.5, 1.0));
        assert_eq!(frame(Vec::new()), (0.0, 1.0));
        assert_eq!(frame(vec![touch(1, egui::TouchPhase::End, 100.0), touch(2, egui::TouchPhase::End, 210.0)]), (0.0, 1.0));
        assert_eq!(frame(vec![touch(3, egui::TouchPhase::Start, 500.0), touch(4, egui::TouchPhase::Start, 600.0)]), (0.0, 1.0));
        assert_eq!(frame(vec![touch(4, egui::TouchPhase::Move, 650.0)]), (0.0, 1.0));
        assert_eq!(frame(vec![egui::Event::Zoom(1.25)]), (0.0, 1.25));
    }

    #[test]
    fn photo_owned_emote_pages_keep_their_generation_independent_of_camera_and_pose() {
        let mut editor = photo();
        editor.revision = 3;
        editor.library.generation = 1;
        editor.library.attempted.extend([avatar_api::ImageKey::Asset(12), avatar_api::ImageKey::Asset(13)]);
        let asset = |id, name: &str| avatar_api::Asset { id, name: name.into(),
            asset_type: avatar_api::AssetType { id: 61, name: "Emotes".into() }, meta: None };
        editor.tx.send((0, Event::Owned(false, Ok(avatar_api::InventoryPage { assets: vec![asset(99, "Old")], cursor: None })))).unwrap();
        editor.tx.send((1, Event::Owned(false, Ok(avatar_api::InventoryPage { assets: vec![asset(12, "First")], cursor: Some("next".into()) })))).unwrap();
        editor.tx.send((1, Event::Owned(true, Ok(avatar_api::InventoryPage { assets: vec![asset(12, "Updated"), asset(13, "Second")], cursor: None })))).unwrap();
        editor.poll(&egui::Context::default());
        assert_eq!(editor.library.assets.iter().map(|asset| (asset.id, asset.name.as_str())).collect::<Vec<_>>(), vec![(12, "Updated"), (13, "Second")]);
        assert!(editor.library.cursor.is_none());
        editor.tx.send((1, Event::Owned(true, Err("page failed".into())))).unwrap();
        editor.poll(&egui::Context::default());
        assert_eq!(editor.library.assets.len(), 2);
        assert_eq!(editor.library.error.as_deref(), Some("page failed"));
        assert_eq!(editor.revision, 3);
        assert_eq!(editor.draft, Configuration::default());
    }

    #[test]
    fn photo_save_requires_acceptance_and_matching_fresh_readback() {
        let mut editor = photo();
        editor.draft.emote = 3576686446;
        let requested = editor.draft.customizations();
        editor.received_save(Ok(()), Ok(Vec::new()));
        assert!(editor.dirty());
        assert!(!editor.take_saved_notice());
        assert!(editor.error.as_ref().unwrap().contains("not confirmed"));
        editor.received_save(Err("rejected".into()), Ok(requested.clone()));
        assert!(editor.dirty());
        assert!(!editor.take_saved_notice());
        assert_eq!(editor.error.as_deref(), Some("rejected"));
        editor.received_save(Ok(()), Ok(requested));
        assert!(!editor.dirty());
        assert!(editor.error.is_none());
        assert!(editor.take_saved_notice());
        assert!(!editor.take_saved_notice());
    }

    #[test]
    fn r6_and_default_pose_selection_complete_without_an_animation_request() {
        let ctx = egui::Context::default();
        let mut editor = photo();
        let mut scene = crate::avatar_photo_scene::tests::scene();
        scene.avatar.r15 = false;
        editor.scene = Some(Box::new(scene));
        editor.choose_emote(&ctx, 3576686446);
        editor.poll(&ctx);
        assert!(!editor.posing);
        assert!(editor.error.is_none());
        assert_eq!((editor.preview_emote, editor.draft.emote), (3576686446, 3576686446));
        assert!(editor.dirty());
        assert_eq!(editor.baseline.emote, 0);
        editor.scene.as_mut().unwrap().avatar.r15 = true;
        editor.choose_emote(&ctx, 0);
        editor.poll(&ctx);
        assert!(!editor.posing);
        assert!(editor.error.is_none());
        assert_eq!((editor.preview_emote, editor.draft.emote), (0, 0));
        assert!(!editor.dirty());
    }

    #[test]
    fn photo_failed_verification_retains_draft_and_locks_saving_until_reload() {
        let mut editor = photo();
        editor.draft.camera.y_rot_deg = 45.0;
        editor.saving = true;
        editor.received_save(Ok(()), Err("read failed".into()));
        assert!(!editor.saving);
        assert_eq!(editor.draft.camera.y_rot_deg, 45.0);
        assert!(editor.dirty());
        assert!(editor.saved.is_none());
        assert!(!editor.take_saved_notice());
        assert!(editor.error.as_ref().unwrap().contains("Reload before saving again"));
    }

    #[test]
    fn photo_back_stale_events_and_replaced_sessions_do_not_accept_a_save() {
        let mut editor = photo();
        assert!(editor.back());
        editor.draft.camera.y_rot_deg = 30.0;
        assert!(!editor.back());
        assert!(editor.confirm_discard);
        assert!(!editor.back());
        assert!(!editor.confirm_discard);
        editor.saving = true;
        assert!(!editor.back());
        assert!(!editor.confirm_discard);
        editor.revision = 2;
        editor.tx.send((1, Event::Saved(Ok(()), Ok(editor.draft.customizations())))).unwrap();
        editor.poll(&egui::Context::default());
        assert!(editor.saving);
        assert!(editor.dirty());
        assert!(!editor.take_saved_notice());
        assert!(editor.same_session(Some(&editor.session.clone())));
        assert!(!editor.same_session(None));
        let replacement = crate::profile::tests::test_session();
        assert_eq!(replacement.profile.id, editor.session.profile.id);
        assert!(!editor.same_session(Some(&replacement)));
    }
}
