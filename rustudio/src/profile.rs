use std::sync::{Arc, mpsc};

use egui::{RichText, Vec2};
use serde::Deserialize;

use crate::account::{Result, RobloxSession};
use crate::avatar_api::public_json;
use crate::{catalog, connections_api, style};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Identity {
    id: u64,
    name: String,
    display_name: String,
    description: String,
    created: String,
    is_banned: bool,
    has_verified_badge: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreationPage {
    data: Vec<Creation>,
    next_page_cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Creation {
    id: u64,
    name: String,
    description: String,
    root_place: Option<Place>,
}

#[derive(Deserialize)]
struct Place { id: u64 }

#[derive(Clone, Copy, PartialEq)]
enum Tab { About, Creations }

pub(crate) enum Action { Back, Avatar(u64), Experience(u64) }

enum Event {
    Identity(Result<Identity>),
    Count(usize, Result<u64>),
    Portrait(Option<egui::ColorImage>),
    Creations(Result<CreationPage>),
}

pub(crate) struct Profile {
    user: Option<u64>,
    identity: Option<Identity>,
    counts: [Option<u64>; 3],
    counts_loading: usize,
    portrait: Option<egui::TextureHandle>,
    loading: bool,
    portrait_loading: bool,
    tab: Tab,
    errors: Vec<String>,
    creations: catalog::Feed,
    creations_requested: bool,
    creations_loading: bool,
    creations_error: Option<String>,
    cursor: Option<String>,
    tx: mpsc::Sender<Event>,
    rx: mpsc::Receiver<Event>,
    offline: bool,
}

impl Profile {
    pub fn new(offline: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            user: None, identity: None, counts: [None; 3], counts_loading: 0, portrait: None,
            loading: false, portrait_loading: false, tab: Tab::About, errors: Vec::new(),
            creations: catalog::Feed::new(offline), creations_requested: false,
            creations_loading: false, creations_error: None, cursor: None,
            tx, rx, offline,
        }
    }

    pub fn open(&mut self, ctx: &egui::Context, user: u64) {
        *self = Self::new(self.offline);
        self.user = Some(user);
        if self.offline { return; }
        self.loading = true;
        self.counts_loading = 3;
        self.portrait_loading = true;
        let (tx, context) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Event::Identity(public_json(&format!("https://users.roblox.com/v1/users/{user}"))));
            context.request_repaint();
        });
        for (index, kind) in ["friends", "followers", "followings"].into_iter().enumerate() {
            let (tx, ctx) = (self.tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                #[derive(Deserialize)]
                struct Count { count: u64 }
                let result: Result<Count> = public_json(&format!("https://friends.roblox.com/v1/users/{user}/{kind}/count"));
                let _ = tx.send(Event::Count(index, result.map(|result| result.count)));
                ctx.request_repaint();
            });
        }
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let image = connections_api::headshots(&[user], 420).into_iter().next().map(|(_, image)| image);
            let _ = tx.send(Event::Portrait(image));
            ctx.request_repaint();
        });
    }

    pub fn busy(&self) -> bool {
        self.loading || self.counts_loading > 0 || self.portrait_loading || self.creations_loading || self.creations.pending_images > 0
    }

    fn load_creations(&mut self, ctx: &egui::Context) {
        let Some(user) = self.user else { return; };
        if self.offline || self.creations_loading { return; }
        self.creations_loading = true;
        self.creations_requested = true;
        self.creations_error = None;
        let mut url = url::Url::parse(&format!("https://games.roblox.com/v2/users/{user}/games")).unwrap();
        url.query_pairs_mut().append_pair("accessFilter", "Public").append_pair("sortOrder", "Desc").append_pair("limit", "10");
        if let Some(cursor) = &self.cursor { url.query_pairs_mut().append_pair("cursor", cursor); }
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Event::Creations(public_json(url.as_str())));
            ctx.request_repaint();
        });
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Identity(result) => {
                    self.loading = false;
                    match result {
                        Ok(identity) => self.identity = Some(identity),
                        Err(error) => self.errors.push(error),
                    }
                }
                Event::Count(index, result) => {
                    self.counts_loading -= 1;
                    match result {
                        Ok(count) => self.counts[index] = Some(count),
                        Err(error) => self.errors.push(error),
                    }
                }
                Event::Portrait(image) => {
                    self.portrait_loading = false;
                    self.portrait = image.map(|image| ctx.load_texture("profile-portrait", image, Default::default()));
                }
                Event::Creations(result) => {
                    self.creations_loading = false;
                    match result {
                        Ok(page) => {
                            self.cursor = page.next_page_cursor.filter(|cursor| !cursor.is_empty());
                            for game in page.data {
                                let Some(place) = game.root_place else { continue; };
                                if self.creations.games.iter().any(|existing| existing.universe_id == game.id) { continue; }
                                self.creations.games.push(catalog::Experience {
                                    universe_id: game.id, place_id: place.id, name: game.name,
                                    creator: self.identity.as_ref().unwrap().name.clone(), description: game.description,
                                    playing: None, rating: None, genre: String::new(),
                                });
                            }
                        }
                        Err(error) => self.creations_error = Some(error),
                    }
                }
            }
        }
        self.creations.poll(ctx);
    }

    pub fn show(&mut self, ui: &mut egui::Ui, session: Option<&Arc<RobloxSession>>) -> Option<Action> {
        let mut action = None;
        ui.horizontal(|ui| {
            if ui.button("‹ Back").clicked() { action = Some(Action::Back); }
            if ui.add_enabled(!self.offline && !self.loading, egui::Button::new("Refresh")).clicked()
                && let Some(user) = self.user { self.open(ui.ctx(), user); }
        });
        ui.add_space(20.0);
        if self.loading { ui.spinner(); }
        if self.offline { ui.label("You're offline."); }
        for error in &self.errors { ui.colored_label(ui.visuals().error_fg_color, error); }
        let Some(identity) = &self.identity else { return action; };
        ui.horizontal_wrapped(|ui| {
            let size = ui.available_width().min(160.0);
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
            ui.painter().circle_filled(rect.center(), size / 2.0, style::colors(ui.ctx()).surface);
            if let Some(portrait) = &self.portrait {
                egui::Image::new(portrait).corner_radius((size / 2.0) as u8).paint_at(ui, rect);
            }
            if self.portrait_loading { ui.spinner(); }
            ui.vertical(|ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(style::bold(&identity.display_name, 32.0));
                    if identity.has_verified_badge {
                        let (rect, response) = ui.allocate_exact_size(Vec2::splat(24.0), egui::Sense::hover());
                        style::icon(ui.painter(), rect, "verified", style::BLUE);
                        response.on_hover_text("Verified");
                    }
                });
                ui.label(RichText::new(format!("@{}", identity.name)).color(style::colors(ui.ctx()).muted));
                if identity.is_banned {
                    ui.label("Account unavailable");
                    return;
                }
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    for (index, label) in ["Connections", "Followers", "Following"].into_iter().enumerate() {
                        let count = self.counts[index].map(|count| count.to_string()).unwrap_or_else(|| "—".into());
                        ui.label(format!("{count} {label}"));
                    }
                });
                ui.add_space(8.0);
                let own = session.is_some_and(|session| session.profile.id == identity.id);
                if ui.button(if own { "Edit Avatar" } else { "View Avatar" }).clicked() { action = Some(Action::Avatar(identity.id)); }
            });
        });
        if identity.is_banned { return action; }
        ui.add_space(24.0);
        ui.horizontal(|ui| {
            if ui.selectable_label(self.tab == Tab::About, "About").clicked() { self.tab = Tab::About; }
            if ui.selectable_label(self.tab == Tab::Creations, "Creations").clicked() { self.tab = Tab::Creations; }
        });
        ui.separator();
        if self.tab == Tab::About {
            ui.add_space(12.0);
            ui.label(style::bold("About", 22.0));
            ui.label(&identity.description);
            ui.add_space(24.0);
            ui.label(style::bold("Join Date", 18.0));
            ui.label(identity.created.split('T').next().unwrap_or(&identity.created));
            return action;
        }
        if !self.creations_requested { self.load_creations(ui.ctx()); }
        if let Some(error) = &self.creations_error {
            ui.colored_label(ui.visuals().error_fg_color, error);
            if ui.button("Retry").clicked() { self.load_creations(ui.ctx()); }
        }
        if self.creations.games.is_empty() && !self.creations_loading && self.creations_error.is_none() {
            ui.label("No public experiences.");
        }
        let columns = ((ui.available_width() + 16.0) / 196.0).floor().max(1.0) as usize;
        let width = (ui.available_width() - 16.0 * (columns - 1) as f32) / columns as f32;
        egui::Grid::new("profile-creations").spacing([16.0, 20.0]).show(ui, |ui| {
            for index in 0..self.creations.games.len() {
                let game = self.creations.games[index].clone();
                let unavailable = self.creations.image_unavailable(game.universe_id);
                let response = crate::game_card(ui, &game, self.creations.textures.get(&game.universe_id), unavailable, width);
                if ui.is_rect_visible(response.rect) { self.creations.want_image(game.universe_id); }
                if response.clicked() { action = Some(Action::Experience(game.universe_id)); }
                if (index + 1) % columns == 0 { ui.end_row(); }
            }
        });
        if self.creations_loading { ui.spinner(); }
        if self.cursor.is_some() && ui.add_enabled(!self.creations_loading, egui::Button::new("Load more")).clicked() {
            self.load_creations(ui.ctx());
        }
        self.creations.fetch_images(ui.ctx());
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_profiles_disconnects_old_public_data_and_images() {
        let ctx = egui::Context::default();
        let mut profile = Profile::new(true);
        profile.open(&ctx, 1);
        let previous = profile.tx.clone();
        profile.open(&ctx, 156);
        assert!(previous.send(Event::Count(0, Ok(200))).is_err());
        profile.poll(&ctx);
        assert_eq!(profile.user, Some(156));
        assert_eq!(profile.counts, [None; 3]);
        assert!(profile.identity.is_none());
        assert!(profile.portrait.is_none());
    }

    #[test]
    fn public_profile_avatar_action_renders_at_all_supported_widths() {
        let ctx = egui::Context::default();
        crate::style::install(&ctx);
        let mut profile = Profile::new(true);
        profile.open(&ctx, 1);
        profile.identity = Some(Identity {
            id: 1, name: "Roblox".into(), display_name: "Roblox".into(),
            description: "Welcome to the Roblox profile!".into(), created: "2006-02-27T21:06:40.3Z".into(),
            is_banned: false, has_verified_badge: true,
        });
        for width in [480.0, 700.0, 1440.0] {
            for theme in [egui::ThemePreference::Dark, egui::ThemePreference::Light] {
                ctx.set_theme(theme);
                let mut output = ctx.run_ui(egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(width, 1000.0))),
                    ..Default::default()
                }, |ui| {
                    profile.show(ui, None);
                });
                let button = output.shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.job.text == "View Avatar" => Some(text.pos + text.galley.size() / 2.0),
                    _ => None,
                }).unwrap();
                output.textures_delta.clear();
                for pressed in [true, false] {
                    let mut action = None;
                    let mut output = ctx.run_ui(egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(width, 1000.0))),
                        events: vec![egui::Event::PointerMoved(button), egui::Event::PointerButton {
                            pos: button, button: egui::PointerButton::Primary, pressed, modifiers: Default::default(),
                        }],
                        ..Default::default()
                    }, |ui| {
                        action = profile.show(ui, None);
                    });
                    if !pressed { assert!(matches!(action, Some(Action::Avatar(1)))); }
                    assert!(output.platform_output.commands.iter().all(|command| !matches!(command, egui::OutputCommand::OpenUrl(_))));
                    output.textures_delta.clear();
                }
            }
        }
    }

    #[test]
    #[ignore = "uses live public Roblox APIs"]
    fn live_identity_and_public_creations_decode_without_login() {
        let identity: Identity = public_json("https://users.roblox.com/v1/users/1").unwrap();
        assert_eq!(identity.id, 1);
        assert_eq!(identity.name, "Roblox");
        let page: CreationPage = public_json("https://games.roblox.com/v2/users/1/games?accessFilter=Public&sortOrder=Desc&limit=10").unwrap();
        assert!(!page.data.is_empty());
        assert!(page.data.iter().any(|game| game.root_place.is_some()));
    }
}
