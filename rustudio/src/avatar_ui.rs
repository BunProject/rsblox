use egui::{Color32, FontId, Rect, RichText, Sense, Stroke, Vec2};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, mpsc};

use crate::account::{Result, RobloxSession};
use crate::avatar_api::{self as api, Avatar, ImageKey, InventoryPage, Mutation, Outfit, Rules};
use crate::style::{self, BLUE, bold};

#[path = "avatar_emotes.rs"]
mod emotes;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Category {
    #[default]
    Wearing,
    Clothing,
    Accessories,
    Body,
    Animations,
    Emotes,
    Characters,
}

impl Category {
    fn types(self) -> &'static [u32] {
        match self {
            Self::Clothing => &[65, 64, 66, 67, 68, 69, 72, 70, 71, 11, 12, 2],
            Self::Accessories => &[8, 41, 42, 43, 44, 45, 46, 47, 76, 77, 88, 89, 90, 19],
            Self::Body => &[79, 17, 18, 27, 28, 29, 30, 31],
            Self::Animations => &[51, 55, 53, 52, 50, 48, 54, 78, 61],
            Self::Emotes => &[61],
            _ => &[],
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
enum BodyTab { #[default] Shape, Skin, Parts }

#[derive(Clone)]
enum OutfitDialog {
    Create(String),
    Rename(Outfit, String),
    Replace(Outfit),
    Delete(Outfit),
}

enum Event {
    Avatar(Result<Avatar>),
    Rules(Result<Rules>),
    Outfits(Result<Vec<Outfit>>),
    Emotes(Result<Vec<api::Emote>>),
    EmotesSaved(Result<()>, Result<Vec<api::Emote>>),
    Loaded,
    Inventory(u32, Result<InventoryPage>),
    Images(Result<Vec<(ImageKey, egui::ColorImage)>>),
    Mutated(Result<()>, Result<Avatar>, Result<Vec<Outfit>>, bool),
}

pub(crate) struct AvatarEditor {
    session: Option<Arc<RobloxSession>>,
    pub user_id: Option<u64>,
    pub loading: bool,
    saving: bool,
    avatar: Option<Avatar>,
    draft: Option<Avatar>,
    emotes: Option<Vec<api::Emote>>,
    emote_draft: Option<Vec<api::Emote>>,
    emote_requested: bool,
    emote_loading: bool,
    emote_error: Option<String>,
    emote_slot: u8,
    rules: Option<Rules>,
    outfits: Vec<Outfit>,
    inventory: HashMap<u32, InventoryPage>,
    inventory_loading: HashSet<u32>,
    inventory_errors: HashMap<u32, String>,
    textures: HashMap<ImageKey, egui::TextureHandle>,
    asked: HashSet<ImageKey>,
    pub pending_images: usize,
    pub viewer: crate::avatar3d::Viewer,
    generation: u64,
    tx: mpsc::Sender<(u64, Event)>,
    rx: mpsc::Receiver<(u64, Event)>,
    category: Category,
    body_tab: BodyTab,
    asset_type: u32,
    body_region: &'static str,
    search: String,
    status: Option<String>,
    error: Option<String>,
    dialog: Option<OutfitDialog>,
    item_editor: Option<u64>,
    offline: bool,
}

impl AvatarEditor {
    pub fn new(offline: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            session: None, user_id: None, loading: false, saving: false,
            avatar: None, draft: None, rules: None, outfits: Vec::new(),
            emotes: None, emote_draft: None, emote_requested: false, emote_loading: false, emote_error: None, emote_slot: 1,
            inventory: HashMap::new(), inventory_loading: HashSet::new(), inventory_errors: HashMap::new(),
            textures: HashMap::new(), asked: HashSet::new(), pending_images: 0,
            viewer: crate::avatar3d::Viewer::new(offline),
            generation: 0, tx, rx, category: Category::Wearing, body_tab: BodyTab::Shape,
            asset_type: 0, body_region: "All", search: String::new(), status: None,
            error: None, dialog: None, item_editor: None, offline,
        }
    }

    pub fn open_characters(&mut self) {
        self.category = Category::Characters;
        self.search.clear();
        self.asset_type = 0;
    }

    pub fn open_emotes(&mut self) {
        self.category = Category::Emotes;
        self.search.clear();
        self.asset_type = 61;
    }

    pub fn sync_session(&mut self, ctx: &egui::Context, session: Option<Arc<RobloxSession>>) {
        if matches!((&self.session, &session), (Some(old), Some(new)) if Arc::ptr_eq(old, new))
            || (self.session.is_none() && session.is_none()) { return }
        let generation = self.generation + 1;
        let mut fresh = Self::new(self.offline);
        std::mem::swap(&mut fresh.viewer, &mut self.viewer);
        *self = fresh;
        self.generation = generation;
        self.session = session;
        self.user_id = self.session.as_ref().map(|session| session.profile.id);
        self.reload(ctx);
    }

    pub fn preview_user(&mut self, ctx: &egui::Context, user: u64) {
        self.user_id = Some(user);
        self.reload(ctx);
    }

    pub fn close_dialog(&mut self) { self.dialog = None; self.item_editor = None; }

    fn dirty(&self) -> bool { self.avatar != self.draft }

    fn can_edit(&self) -> bool {
        self.session.is_some() && self.avatar.is_some() && self.draft.is_some() && self.rules.is_some() && !self.loading && !self.saving
    }

    fn reload(&mut self, ctx: &egui::Context) {
        let Some(user) = self.user_id else { return };
        if self.offline || self.saving { return }
        self.viewer.invalidate();
        self.generation += 1;
        self.pending_images = 0;
        self.asked.clear();
        self.inventory.clear();
        self.inventory_errors.clear();
        self.inventory_loading.clear();
        self.emotes = None;
        self.emote_requested = false;
        self.emote_loading = false;
        self.emote_error = None;
        self.loading = true;
        self.error = None;
        let (session, tx, generation, ctx) = (self.session.clone(), self.tx.clone(), self.generation, ctx.clone());
        std::thread::spawn(move || {
            let send = |event| { let _ = tx.send((generation, event)); ctx.request_repaint(); };
            let avatar = match &session {
                Some(session) => api::avatar(session),
                None => api::public_json(&format!("{}/v2/avatar/users/{user}/avatar", api::BASE)),
            };
            send(Event::Avatar(avatar));
            let rules = match &session {
                Some(session) => session.get(&format!("{}/v1/avatar-rules", api::BASE)),
                None => api::public_json(&format!("{}/v1/avatar-rules", api::BASE)),
            };
            send(Event::Rules(rules));
            if let Some(session) = &session { send(Event::Outfits(api::outfits(session, user))); }
            send(Event::Loaded);
        });
    }

    fn request_images(&mut self, ctx: &egui::Context, keys: Vec<ImageKey>) {
        if self.offline { return }
        let keys: Vec<_> = keys.into_iter().filter(|key| self.asked.insert(*key)).collect();
        for keys in keys.chunks(50) {
            self.pending_images += 1;
            let (keys, tx, generation, ctx) = (keys.to_vec(), self.tx.clone(), self.generation, ctx.clone());
            std::thread::spawn(move || {
                let _ = tx.send((generation, Event::Images(api::thumbnails(&keys))));
                ctx.request_repaint();
            });
        }
    }

    pub fn poll(&mut self, ctx: &egui::Context, viewer_session: Option<Arc<RobloxSession>>) {
        self.viewer.sync_user(self.user_id, viewer_session.or_else(|| self.session.clone()));
        self.viewer.poll(ctx);
        while let Ok((generation, event)) = self.rx.try_recv() {
            if generation != self.generation { continue }
            match event {
                Event::Avatar(result) => match result {
                    Ok(avatar) => { self.draft = Some(avatar.clone()); self.avatar = Some(avatar); }
                    Err(error) => self.error = Some(error),
                },
                Event::Rules(result) => match result {
                    Ok(rules) => self.rules = Some(rules),
                    Err(error) => self.error = Some(error),
                },
                Event::Outfits(result) => match result {
                    Ok(outfits) => self.outfits = outfits,
                    Err(error) => self.error = Some(error),
                },
                Event::Emotes(result) => self.received_emotes(result),
                Event::EmotesSaved(result, current) => self.saved_emotes(result, current),
                Event::Loaded => {
                    self.loading = false;
                    if let Some(user) = self.user_id { self.request_images(ctx, vec![ImageKey::Avatar(user)]); }
                }
                Event::Inventory(kind, result) => {
                    self.inventory_loading.remove(&kind);
                    match result {
                        Ok(mut page) => {
                            match self.inventory.entry(kind) {
                                std::collections::hash_map::Entry::Occupied(mut entry) => {
                                    let previous = entry.get_mut();
                                    page.assets.retain(|asset| !previous.assets.iter().any(|old| old.id == asset.id));
                                    previous.assets.extend(page.assets);
                                    previous.cursor = page.cursor;
                                }
                                std::collections::hash_map::Entry::Vacant(entry) => { entry.insert(page); }
                            }
                            self.inventory_errors.remove(&kind);
                        }
                        Err(error) => { self.inventory_errors.insert(kind, error); }
                    }
                }
                Event::Images(result) => {
                    self.pending_images = self.pending_images.saturating_sub(1);
                    match result {
                        Ok(images) => {
                            for (key, image) in images {
                                self.textures.insert(key, ctx.load_texture(format!("avatar-{key:?}"), image, egui::TextureOptions::LINEAR));
                            }
                        }
                        Err(error) => self.error = Some(format!("Some avatar/item images could not load: {error} Use Refresh item images.")),
                    }
                }
                Event::Mutated(result, avatar, outfits, keep_draft) => {
                    self.saving = false;
                    let keep_draft = keep_draft || result.is_err();
                    self.status = result.as_ref().ok().map(|_| "Saved to Roblox. The avatar image may take a moment to update.".into());
                    self.error = result.err().map(|error| format!("{error} Some earlier changes may have succeeded; the current avatar has been reloaded where possible."));
                    match avatar {
                        Ok(avatar) => {
                            if !keep_draft { self.draft = Some(avatar.clone()); }
                            self.avatar = Some(avatar);
                        }
                        Err(error) => {
                            self.avatar = None;
                            self.status = None;
                            self.error = Some(format!("Could not verify the saved avatar: {error} Use Reload before editing again."));
                        }
                    }
                    match outfits {
                        Ok(outfits) => self.outfits = outfits,
                        Err(error) => self.error = Some(error),
                    }
                    self.asked.retain(|key| !matches!(key, ImageKey::Avatar(_) | ImageKey::Outfit(_)));
                    self.textures.retain(|key, _| !matches!(key, ImageKey::Avatar(_) | ImageKey::Outfit(_)));
                    if let Some(user) = self.user_id { self.request_images(ctx, vec![ImageKey::Avatar(user)]); }
                    self.viewer.invalidate();
                }
            }
        }
        self.viewer.sync_draft(self.draft.as_ref().filter(|_| self.session.is_some() && self.dirty()));
    }

    fn load_inventory(&mut self, ctx: &egui::Context, more: bool) {
        let Some(session) = self.session.clone() else { return };
        let kind = self.asset_type;
        if self.offline || kind == 0 || self.inventory_loading.contains(&kind) { return }
        if !more && (self.inventory.contains_key(&kind) || self.inventory_errors.contains_key(&kind)) { return }
        let cursor = self.inventory.get(&kind).and_then(|page| page.cursor.clone());
        if more && cursor.is_none() { return }
        self.inventory_loading.insert(kind);
        let name = self.type_name(kind);
        let (tx, generation, ctx) = (self.tx.clone(), self.generation, ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send((generation, Event::Inventory(kind, api::inventory(&session, kind, &name, cursor.as_deref()))));
            ctx.request_repaint();
        });
    }

    fn mutate(&mut self, ctx: &egui::Context, mutation: Mutation) {
        let Some(session) = self.session.clone() else { return };
        if self.offline || !self.can_edit() { return }
        self.saving = true;
        self.error = None;
        self.status = Some("Saving to Roblox…".into());
        let (tx, generation, ctx) = (self.tx.clone(), self.generation, ctx.clone());
        std::thread::spawn(move || {
            let keep_draft = !matches!(&mutation, Mutation::Apply { .. } | Mutation::WearOutfit(_));
            let result = api::mutate(&session, &mutation);
            let avatar = api::avatar(&session);
            let outfits = api::outfits(&session, session.profile.id);
            let _ = tx.send((generation, Event::Mutated(result, avatar, outfits, keep_draft)));
            ctx.request_repaint();
        });
    }

    fn type_name(&self, id: u32) -> String {
        self.rules.as_ref().and_then(|rules| rules.wearable_asset_types.iter().find(|rule| rule.id == id))
            .map(|rule| rule.name.clone()).unwrap_or_else(|| match id {
                17 => "Classic Heads".into(), 18 => "Classic Faces".into(), _ => format!("Asset type {id}"),
            })
    }

    pub fn show(&mut self, ui: &mut egui::Ui) -> bool {
        let ctx = ui.ctx().clone();
        let mut login = false;
        ui.horizontal(|ui| {
            ui.label(bold("Avatar", 32.0));
            if self.loading || self.saving { ui.spinner(); }
        });
        if self.session.is_none() {
            let caption = match self.user_id {
                Some(user) => format!("User {user} · read-only"),
                None => "Log in to customize your Roblox avatar and browse your wardrobe.".into(),
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(caption).color(style::colors(ui.ctx()).muted));
                if !self.viewer.authenticated() && ui.button("Log In").clicked() { login = true; }
            });
        }
        if let Some(session) = &self.session {
            ui.label(RichText::new(session.display()).color(style::colors(ui.ctx()).muted));
        }
        ui.add_space(16.0);
        let wide = ui.available_width() >= 850.0;
        if wide {
            let preview_width = (ui.available_width() * 0.32).clamp(290.0, 400.0);
            let wardrobe_width = ui.available_width() - preview_width - 24.0;
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(Vec2::new(preview_width, 600.0), egui::Layout::top_down(egui::Align::Min), |ui| self.preview(ui));
                ui.add_space(12.0);
                ui.allocate_ui_with_layout(Vec2::new(wardrobe_width, 600.0), egui::Layout::top_down(egui::Align::Min), |ui| self.wardrobe(ui));
            });
        }
        if !wide {
            self.preview(ui);
            ui.add_space(20.0);
            self.wardrobe(ui);
        }
        if let Some(status) = &self.status { ui.label(RichText::new(status).size(13.0).color(style::colors(ui.ctx()).muted)); }
        if let Some(error) = &self.error { ui.label(RichText::new(error).size(14.0).color(Color32::from_rgb(255, 174, 150))); }
        self.outfit_dialog(&ctx);
        self.adjust_item(&ctx);
        login
    }

    fn preview(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let width = ui.available_width();
        egui::Frame::new().fill(style::colors(ui.ctx()).surface).corner_radius(12).inner_margin(16).show(ui, |ui| {
            ui.set_width(width - 32.0);
            ui.horizontal(|ui| {
                ui.label(bold("Avatar", 18.0));
                ui.selectable_value(&mut self.viewer.three_dimensional, true, "3D");
                ui.selectable_value(&mut self.viewer.three_dimensional, false, "2D");
            });
            let size = match ui.ctx().content_rect().width() < 1000.0 {
                true => 220.0,
                false => (width - 32.0).clamp(260.0, 400.0),
            };
            if self.viewer.three_dimensional || self.viewer.previewing() { self.viewer.show(ui, Vec2::new(width - 32.0, size + 55.0)); }
            if !self.viewer.three_dimensional && !self.viewer.previewing() {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(width - 32.0, size + 55.0), Sense::hover());
                ui.painter().add(egui::Shape::ellipse_filled(egui::pos2(rect.center().x, rect.bottom() - 28.0), Vec2::new(size * 0.32, 15.0), style::colors(ui.ctx()).background));
                let texture = self.user_id.and_then(|user| self.textures.get(&ImageKey::Avatar(user)));
                if let Some(texture) = texture {
                    let target = Rect::from_center_size(rect.center() - Vec2::new(0.0, 12.0), Vec2::splat(size));
                    egui::Image::new(texture).paint_at(ui, target);
                }
                if texture.is_none() {
                    style::icon(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(80.0)), "avatar", style::colors(ui.ctx()).muted);
                    let caption = match (self.user_id, self.loading, self.pending_images > 0) {
                        (None, _, _) => "Log in to see your avatar",
                        (_, true, _) | (_, _, true) => "Loading avatar image…",
                        _ => "Image not ready · use Refresh",
                    };
                    ui.painter().text(rect.center_bottom() - Vec2::new(0.0, 63.0), egui::Align2::CENTER_CENTER,
                        caption, FontId::proportional(13.0), style::colors(ui.ctx()).muted);
                }
            }
            if self.dirty() { ui.label(RichText::new("Unsaved changes").size(12.0).color(style::colors(ui.ctx()).muted)); }
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(self.user_id.is_some() && !self.offline && !self.viewer.loading, egui::Button::new("Refresh")).clicked()
                    && let Some(user) = self.user_id {
                    self.asked.remove(&ImageKey::Avatar(user));
                    self.request_images(&ctx, vec![ImageKey::Avatar(user)]);
                    self.viewer.refresh(&ctx);
                }
                if self.viewer.three_dimensional && ui.button("Reset view").clicked() { self.viewer.reset_camera(); }
                if self.session.is_some() && ui.add_enabled(self.can_edit(), egui::Button::new("Redraw")).clicked() { self.mutate(&ctx, Mutation::Redraw); }
            });
            ui.add_space(12.0);
            if self.session.is_some() {
                if ui.add_enabled(self.can_edit() && self.dirty(), egui::Button::new(bold("Apply changes", 16.0).color(style::TEXT)).fill(BLUE)
                    .min_size(Vec2::new(ui.available_width(), 42.0))).clicked() {
                    self.mutate(&ctx, Mutation::Apply { before: self.avatar.clone().unwrap(), after: self.draft.clone().unwrap() });
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(self.dirty() && !self.saving, egui::Button::new("Discard changes")).clicked() {
                        self.draft = self.avatar.clone();
                        self.error = None;
                    }
                    if ui.add_enabled(self.user_id.is_some() && !self.saving && !self.loading && !self.offline, egui::Button::new("Reload")).clicked() {
                        if self.dirty() && self.avatar.is_some() {
                            self.error = Some("Discard or apply your changes before reloading.".into());
                        }
                        if !self.dirty() || self.avatar.is_none() { self.reload(&ctx); }
                    }
                });
            }
        });
        ui.add_space(10.0);
        if ui.button("Open Avatar Marketplace ↗").clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab("https://www.roblox.com/catalog"));
        }
    }

    fn wardrobe(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            for (label, category) in [("Customize", Category::Wearing), ("Characters", Category::Characters)] {
                let active = (category == Category::Characters) == (self.category == Category::Characters);
                if ui.add(egui::Button::new(bold(label, 20.0)
                    .color(match active { true => style::colors(ui.ctx()).text, false => style::colors(ui.ctx()).muted }))
                    .selected(active).frame(false)).clicked() {
                    self.category = category; self.search.clear(); self.asset_type = 0;
                }
            }
        });
        ui.separator();
        if self.category == Category::Characters {
            self.characters(ui);
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for (category, label) in [(Category::Wearing, "Currently Wearing"), (Category::Clothing, "Clothing"),
                (Category::Accessories, "Accessories"), (Category::Body, "Head & Body"), (Category::Animations, "Animations"), (Category::Emotes, "Emotes")] {
                if ui.selectable_label(self.category == category, label).clicked() {
                    self.category = category; self.search.clear();
                    self.asset_type = category.types().first().copied().unwrap_or(0);
                }
            }
        });
        ui.add_space(12.0);
        if self.category == Category::Body {
            ui.horizontal(|ui| {
                for (tab, label) in [(BodyTab::Shape, "Scale & Build"), (BodyTab::Skin, "Skin Tone"), (BodyTab::Parts, "Body Parts")] {
                    if ui.selectable_label(self.body_tab == tab, label).clicked() { self.body_tab = tab; }
                }
            });
            if self.body_tab != BodyTab::Parts {
                self.body_controls(ui);
                return;
            }
        }
        if self.category != Category::Wearing {
            let types = self.category.types();
            if !types.contains(&self.asset_type) { self.asset_type = types[0]; }
            ui.horizontal_wrapped(|ui| {
                for id in types {
                    if ui.add(egui::Button::new(RichText::new(self.type_name(*id)).size(12.0))
                        .selected(self.asset_type == *id).corner_radius(16)).clicked() {
                        self.asset_type = *id;
                    }
                }
            });
            self.load_inventory(&ctx, false);
        }
        let editing_emotes = self.asset_type == 61 && self.category != Category::Wearing;
        if editing_emotes && !self.emote_controls(ui) { return; }
        ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Search your items").desired_width(f32::INFINITY));
        ui.add_space(10.0);
        let source = match self.category {
            Category::Wearing => self.draft.as_ref().map(|avatar| avatar.assets.clone()).unwrap_or_default(),
            _ => self.inventory.get(&self.asset_type).map(|page| page.assets.clone()).unwrap_or_default(),
        };
        let query = self.search.trim().to_lowercase();
        let items: Vec<_> = source.into_iter().filter(|asset| asset.name.to_lowercase().contains(&query)).collect();
        self.request_images(&ctx, items.iter().map(|asset| ImageKey::Asset(asset.id)).collect());
        if items.is_empty() {
            let caption = match self.inventory_loading.contains(&self.asset_type) || self.loading {
                true => "Loading your items…",
                false => "No items to show in this category.",
            };
            ui.add_space(28.0);
            ui.label(RichText::new(caption).color(style::colors(ui.ctx()).muted));
            if self.session.is_none() && !self.viewer.authenticated() { ui.label(RichText::new("Log in to browse items you own.").size(13.0).color(style::colors(ui.ctx()).muted)); }
        }
        let columns = ((ui.available_width() + 12.0) / 138.0).floor().max(1.0) as usize;
        let width = ((ui.available_width() - 12.0 * (columns - 1) as f32) / columns as f32).floor();
        egui::Grid::new(("wardrobe", self.category as u8, self.asset_type)).spacing(Vec2::new(12.0, 18.0)).show(ui, |ui| {
            for (index, asset) in items.iter().enumerate() {
                let selected = match editing_emotes {
                    true => self.emote_draft.as_ref().is_some_and(|emotes| emotes.iter().any(|emote| emote.position == self.emote_slot && emote.asset_id == asset.id)),
                    false => self.draft.as_ref().is_some_and(|avatar| avatar.wearing(asset.id)),
                };
                let response = ui.add_enabled_ui(!editing_emotes || self.can_edit_emotes(), |ui|
                    item_card(ui, &asset.name, self.textures.get(&ImageKey::Asset(asset.id)), selected, width)).inner;
                if response.clicked() && editing_emotes && self.can_edit_emotes() {
                    let emotes = self.emote_draft.as_mut().unwrap();
                    emotes.retain(|emote| emote.position != self.emote_slot);
                    emotes.push(api::Emote { asset_id: asset.id, asset_name: asset.name.clone(), position: self.emote_slot });
                    emotes.sort_by_key(|emote| emote.position);
                    self.status = None;
                }
                if response.clicked() && !editing_emotes && self.can_edit() {
                    self.error = self.draft.as_mut().unwrap().toggle(asset, self.rules.as_ref().unwrap()).err();
                }
                response.context_menu(|ui| {
                    ui.label(&asset.name);
                    if selected && !editing_emotes && ui.button("Adjust item").clicked() {
                        self.item_editor = Some(asset.id);
                        ui.close();
                    }
                    if ui.button("View item on Roblox ↗").clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(format!("https://www.roblox.com/catalog/{}", asset.id)));
                        ui.close();
                    }
                });
                if (index + 1) % columns == 0 { ui.end_row(); }
            }
        });
        if !items.is_empty() && ui.add_enabled(!self.offline && self.pending_images == 0, egui::Button::new("Refresh item images")).clicked() {
            let keys: Vec<_> = items.iter().map(|asset| ImageKey::Asset(asset.id)).filter(|key| !self.textures.contains_key(key)).collect();
            for key in &keys { self.asked.remove(key); }
            self.error = None;
            self.request_images(&ctx, keys);
        }
        if let Some(error) = self.inventory_errors.get(&self.asset_type).cloned() {
            ui.label(RichText::new(error).color(style::colors(ui.ctx()).muted));
            if ui.button("Retry inventory").clicked() {
                self.inventory_errors.remove(&self.asset_type);
                self.load_inventory(&ctx, self.inventory.contains_key(&self.asset_type));
            }
        }
        if self.inventory.get(&self.asset_type).is_some_and(|page| page.cursor.is_some())
            && ui.add_enabled(!self.inventory_loading.contains(&self.asset_type), egui::Button::new("Load more items")).clicked() {
            self.load_inventory(&ctx, true);
        }
    }

    fn body_controls(&mut self, ui: &mut egui::Ui) {
        let enabled = self.can_edit();
        let Some(avatar) = self.draft.as_mut() else {
            ui.label(RichText::new("Your body settings will load after you log in.").color(style::colors(ui.ctx()).muted));
            return;
        };
        let Some(rules) = &self.rules else { ui.label("Loading Roblox avatar rules…"); return };
        ui.add_space(18.0);
        ui.add_enabled_ui(enabled, |ui| {
            if self.body_tab == BodyTab::Shape {
                ui.label(bold("Avatar type", 19.0));
                ui.horizontal(|ui| {
                    for kind in &rules.player_avatar_types {
                        ui.selectable_value(&mut avatar.player_avatar_type, kind.clone(), kind);
                    }
                });
                ui.add_space(20.0);
                ui.label(bold("Body scale", 19.0));
                for (key, label) in [("height", "Height"), ("width", "Width"), ("head", "Head size"), ("bodyType", "Body type"), ("proportion", "Proportions")] {
                    let Some(rule) = rules.scales.get(key) else { continue };
                    let Some(value) = avatar.scales.get_mut(key) else { continue };
                    ui.add_enabled(avatar.player_avatar_type == "R15", egui::Slider::new(value, rule.min..=rule.max)
                        .step_by(rule.increment).text(label).fixed_decimals(2));
                    ui.add_space(8.0);
                }
                if avatar.player_avatar_type == "R6" { ui.label(RichText::new("Body scaling is available with R15.").color(style::colors(ui.ctx()).muted)); }
            }
            if self.body_tab == BodyTab::Skin {
                ui.label(bold("Skin tone", 19.0));
                ui.label(RichText::new("Choose all body parts, or customize a region.").size(14.0).color(style::colors(ui.ctx()).muted));
                ui.horizontal_wrapped(|ui| {
                    for (key, label) in [("All", "All"), ("headColor3", "Head"), ("torsoColor3", "Torso"),
                        ("leftArmColor3", "Left arm"), ("rightArmColor3", "Right arm"), ("leftLegColor3", "Left leg"), ("rightLegColor3", "Right leg")] {
                        ui.selectable_value(&mut self.body_region, key, label);
                    }
                });
                ui.add_space(12.0);
                ui.horizontal_wrapped(|ui| {
                    for color in &rules.body_colors_palette {
                        let selected = match self.body_region {
                            "All" => avatar.body_color3s.values().all(|value| value.trim_start_matches('#').eq_ignore_ascii_case(color.hex_color.trim_start_matches('#'))),
                            region => avatar.body_color3s.get(region).is_some_and(|value| value.trim_start_matches('#').eq_ignore_ascii_case(color.hex_color.trim_start_matches('#'))),
                        };
                        let (rect, response) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
                        ui.painter().circle_filled(rect.center(), 14.0, color.color());
                        if selected { ui.painter().circle_stroke(rect.center(), 16.0, Stroke::new(2.0, style::colors(ui.ctx()).text)); }
                        if response.on_hover_text(&color.name).clicked() {
                            for (key, value) in &mut avatar.body_color3s {
                                if self.body_region == "All" || key == self.body_region { *value = color.hex_color.trim_start_matches('#').to_owned(); }
                            }
                        }
                    }
                });
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.label("Custom color");
                    let current = avatar.body_color3s.get(self.body_region).or_else(|| avatar.body_color3s.values().next()).cloned().unwrap_or_default();
                    let number = u32::from_str_radix(current.trim_start_matches('#'), 16).unwrap_or(0);
                    let mut rgb = [(number >> 16) as u8, (number >> 8) as u8, number as u8];
                    if ui.color_edit_button_srgb(&mut rgb).changed() {
                        for (key, value) in &mut avatar.body_color3s {
                            if self.body_region == "All" || key == self.body_region { *value = format!("{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]); }
                        }
                    }
                });
            }
        });
    }

    fn characters(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal_wrapped(|ui| {
            ui.label(bold("Saved characters", 20.0));
            if ui.add_enabled(self.can_edit(), egui::Button::new("Create character")).clicked() {
                self.dialog = Some(OutfitDialog::Create(String::new()));
            }
        });
        ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Search your characters").desired_width(f32::INFINITY));
        if self.outfits.is_empty() {
            ui.add_space(30.0);
            ui.label(RichText::new("No saved characters to show.").color(style::colors(ui.ctx()).muted));
        }
        let outfits: Vec<_> = self.outfits.iter().filter(|outfit| outfit.name.to_lowercase().contains(&self.search.to_lowercase())).cloned().collect();
        self.request_images(&ctx, outfits.iter().map(|outfit| ImageKey::Outfit(outfit.id)).collect());
        let columns = ((ui.available_width() + 12.0) / 150.0).floor().max(1.0) as usize;
        let width = ((ui.available_width() - 12.0 * (columns - 1) as f32) / columns as f32).floor();
        egui::Grid::new("saved-characters").spacing(Vec2::new(12.0, 20.0)).show(ui, |ui| {
            for (index, outfit) in outfits.iter().enumerate() {
                ui.vertical(|ui| {
                    let response = item_card(ui, &outfit.name, self.textures.get(&ImageKey::Outfit(outfit.id)), false, width);
                    if response.clicked() && self.can_edit() {
                        if self.dirty() { self.error = Some("Apply or discard your draft before wearing a saved character.".into()); }
                        if !self.dirty() { self.mutate(&ctx, Mutation::WearOutfit(outfit.id)); }
                    }
                    ui.menu_button("•••", |ui| {
                        ui.add_enabled_ui(self.can_edit(), |ui| {
                            if ui.button("Rename").clicked() { self.dialog = Some(OutfitDialog::Rename(outfit.clone(), outfit.name.clone())); ui.close(); }
                            if ui.button("Replace with current look").clicked() { self.dialog = Some(OutfitDialog::Replace(outfit.clone())); ui.close(); }
                            if ui.button("Delete").clicked() { self.dialog = Some(OutfitDialog::Delete(outfit.clone())); ui.close(); }
                        });
                    });
                });
                if (index + 1) % columns == 0 { ui.end_row(); }
            }
        });
    }

    fn adjust_item(&mut self, ctx: &egui::Context) {
        let Some(id) = self.item_editor else { return };
        let enabled = self.can_edit();
        let Some(asset) = self.draft.as_mut().and_then(|avatar| avatar.assets.iter_mut().find(|asset| asset.id == id)) else {
            self.item_editor = None;
            return;
        };
        let response = egui::Modal::new(egui::Id::new("adjust-avatar-item")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 80.0).clamp(220.0, 430.0));
            ui.label(bold(&asset.name, 24.0));
            let kind = match asset.asset_type.id {
                8 => "Hat", 42 => "FaceAccessory", 43 => "NeckAccessory", 44 => "ShoulderAccessory",
                45 => "FrontAccessory", 46 => "BackAccessory", _ => "",
            };
            let mut changed = false;
            let mut meta = asset.meta.clone().unwrap_or_else(|| serde_json::json!({}));
            ui.add_enabled_ui(enabled, |ui| {
                if (64..=72).contains(&asset.asset_type.id) {
                    ui.label(bold("Layered clothing", 18.0));
                    let mut order = meta.get("order").and_then(serde_json::Value::as_u64).unwrap_or(1);
                    if ui.add(egui::DragValue::new(&mut order).range(1..=100).prefix("Layer order: ")).changed() {
                        meta["order"] = order.into(); changed = true;
                    }
                    let mut puffiness = meta.get("puffiness").and_then(serde_json::Value::as_f64).unwrap_or(0.0);
                    if ui.add(egui::Slider::new(&mut puffiness, 0.0..=1.0).text("Puffiness")).changed() {
                        meta["puffiness"] = puffiness.into(); changed = true;
                    }
                }
                if let Some((lower, upper)) = self.rules.as_ref().and_then(|rules|
                    Some((rules.accessory_refinement_lower_bounds.get(kind)?, rules.accessory_refinement_upper_bounds.get(kind)?))) {
                    for (field, title, suffix, min, max, default) in [
                        ("position", "Position", "Position", &lower.position, &upper.position, 0.0),
                        ("rotation", "Rotation", "Rotation", &lower.rotation, &upper.rotation, 0.0),
                        ("scale", "Scale", "Scale", &lower.scale, &upper.scale, 1.0),
                    ] {
                        ui.label(bold(title, 18.0));
                        for axis in ["X", "Y", "Z"] {
                            let key = format!("{}{suffix}", axis.to_lowercase());
                            let (Some(min), Some(max)) = (min.get(&key), max.get(&key)) else { continue };
                            let mut value = meta.get(field).and_then(|value| value.get(axis)).and_then(serde_json::Value::as_f64).unwrap_or(default);
                            if ui.add(egui::Slider::new(&mut value, *min..=*max).text(axis).fixed_decimals(2)).changed() {
                                if meta.get(field).is_none() { meta[field] = serde_json::json!({"X":default,"Y":default,"Z":default}); }
                                meta[field][axis] = value.into(); changed = true;
                            }
                        }
                    }
                }
                if asset.asset_type.id == 79 {
                    let mut animated = !meta.get("staticFacialAnimation").and_then(serde_json::Value::as_bool).unwrap_or(false);
                    if ui.checkbox(&mut animated, "Animate face").changed() {
                        meta["staticFacialAnimation"] = (!animated).into(); changed = true;
                    }
                }
                if changed { meta["version"] = 1.into(); asset.meta = Some(meta); }
            });
            if !matches!(asset.asset_type.id, 8 | 42..=46 | 64..=72 | 79) {
                ui.label(RichText::new("This item has no supported adjustments.").color(style::colors(ui.ctx()).muted));
            }
            if ui.button("Done").clicked() { self.item_editor = None; }
        });
        if response.should_close() { self.item_editor = None; }
    }

    fn outfit_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.dialog.clone() else { return };
        let mut action = None;
        let response = egui::Modal::new(egui::Id::new("outfit-dialog")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 80.0).clamp(220.0, 400.0));
            match &mut dialog {
                OutfitDialog::Create(name) | OutfitDialog::Rename(_, name) => {
                    ui.label(bold("Character name", 24.0));
                    ui.add(egui::TextEdit::singleline(name).char_limit(50).hint_text("Name your character").desired_width(f32::INFINITY));
                }
                OutfitDialog::Replace(outfit) => {
                    ui.label(bold("Replace character?", 24.0));
                    ui.label(format!("Replace ‘{}’ with your current draft?", outfit.name));
                }
                OutfitDialog::Delete(outfit) => {
                    ui.label(bold("Delete character?", 24.0));
                    ui.label(format!("Delete the saved character ‘{}’? This cannot be undone.", outfit.name));
                }
            }
            let valid = match &dialog { OutfitDialog::Create(name) | OutfitDialog::Rename(_, name) => !name.trim().is_empty(), _ => true };
            if ui.add_enabled(valid && self.can_edit(), egui::Button::new("Confirm")).clicked() {
                action = Some(match &dialog {
                    OutfitDialog::Create(name) => Mutation::Create { name: name.clone(), avatar: self.draft.clone().unwrap() },
                    OutfitDialog::Rename(outfit, name) => Mutation::Rename { id: outfit.id, name: name.clone() },
                    OutfitDialog::Replace(outfit) => Mutation::Update { id: outfit.id, name: outfit.name.clone(), avatar: self.draft.clone().unwrap() },
                    OutfitDialog::Delete(outfit) => Mutation::Delete(outfit.id),
                });
            }
            if ui.button("Cancel").clicked() { self.dialog = None; }
        });
        if self.dialog.is_some() { self.dialog = Some(dialog); }
        if response.should_close() { self.dialog = None; }
        if let Some(action) = action { self.dialog = None; self.mutate(ctx, action); }
    }
}

pub(super) fn item_card(ui: &mut egui::Ui, name: &str, texture: Option<&egui::TextureHandle>, selected: bool, width: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, width + 50.0), Sense::click());
    let cover = Rect::from_min_size(rect.min, Vec2::splat(width));
    ui.painter().rect_filled(cover, 9, style::colors(ui.ctx()).hover);
    if let Some(texture) = texture { egui::Image::new(texture).corner_radius(9).paint_at(ui, cover.shrink(4.0)); }
    if texture.is_none() { style::icon(ui.painter(), cover.shrink(width * 0.35), "avatar", style::colors(ui.ctx()).muted); }
    if selected || response.hovered() {
        let color = match selected { true => style::colors(ui.ctx()).text, false => style::colors(ui.ctx()).border };
        ui.painter().rect_stroke(cover.shrink(1.0), 9, Stroke::new(2.0, color), egui::StrokeKind::Inside);
    }
    if selected {
        ui.painter().circle_filled(cover.right_bottom() - Vec2::splat(15.0), 11.0, style::colors(ui.ctx()).text);
        let center = cover.right_bottom() - Vec2::splat(15.0);
        ui.painter().line_segment([center + Vec2::new(-5.0, 0.0), center + Vec2::new(-1.0, 4.0)], Stroke::new(2.0, style::colors(ui.ctx()).background));
        ui.painter().line_segment([center + Vec2::new(-1.0, 4.0), center + Vec2::new(5.0, -4.0)], Stroke::new(2.0, style::colors(ui.ctx()).background));
    }
    let mut job = egui::text::LayoutJob::simple(name.into(), FontId::proportional(14.0), style::colors(ui.ctx()).text, width);
    job.wrap.max_rows = 2;
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(cover.left_bottom() + Vec2::new(0.0, 8.0), galley, style::colors(ui.ctx()).text);
    response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(name)
}

#[cfg(test)]
#[path = "avatar_ui_tests.rs"]
mod tests;
