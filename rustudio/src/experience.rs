use serde::Deserialize;
use std::sync::{Arc, mpsc};
use egui::{RichText, Vec2};
use crate::account::{Result, RobloxSession};
use crate::avatar_api::public_json;
use crate::catalog::Experience;
use crate::style::{self, BLUE, bold};
#[cfg(test)]
use crate::style::HOVER;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Tab { #[default] About, Store, Servers }

#[derive(Deserialize)] struct Data<T> { data: Vec<T> }
#[derive(Deserialize)] #[serde(rename_all = "camelCase")]
struct Creator { id: u64, name: String, #[serde(rename = "type")] kind: String }
#[derive(Deserialize)] #[serde(rename_all = "camelCase")]
struct Metadata {
    root_place_id: u64, name: String, description: Option<String>, creator: Creator,
    playing: u64, visits: u64, max_players: u32, favorited_count: u64,
    created: String, updated: String, genre: Option<String>,
}
#[derive(Deserialize)] #[serde(rename_all = "camelCase")]
struct Media { state: String, image_url: Option<String> }
#[derive(Deserialize)] struct MediaGroup { thumbnails: Vec<Media> }
#[derive(Deserialize)] #[serde(rename_all = "camelCase")]
struct Pass { id: u64, name: String, price: Option<u64>, is_for_sale: bool }
#[derive(Deserialize)] #[serde(rename_all = "camelCase")]
struct PassPage { game_passes: Vec<Pass>, next_page_token: Option<String> }
#[derive(Deserialize)] #[serde(rename_all = "camelCase")]
struct Server { id: String, max_players: u32, playing: u32, ping: Option<u32> }
#[derive(Deserialize)] #[serde(rename_all = "camelCase")]
struct ServerPage { data: Vec<Server>, next_page_cursor: Option<String> }

enum Event {
    Metadata(Result<Metadata>), Image(egui::ColorImage), MediaDone(Result<()>),
    Passes(Result<PassPage>), Servers(Result<ServerPage>),
    Favorite(u64, Result<bool>),
}

pub(crate) struct Details {
    scroll_namespace: egui::Id,
    pub game: Option<Experience>,
    metadata: Option<Metadata>,
    generation: u64,
    tx: mpsc::Sender<(u64, Event)>, rx: mpsc::Receiver<(u64, Event)>,
    pub profile_request: Option<u64>,
    pub loading: bool,
    media_loading: bool,
    media: Vec<egui::TextureHandle>, selected_media: usize,
    tab: Tab, passes: Vec<Pass>, servers: Vec<Server>,
    pass_cursor: Option<String>, server_cursor: Option<String>,
    pass_loaded: bool, server_loaded: bool, tab_loading: bool,
    session: Option<Arc<RobloxSession>>, account_generation: u64,
    favorite: Option<bool>, favorite_busy: bool,
    error: Option<String>, offline: bool,
}

impl Details {
    pub fn new(offline: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        Self { scroll_namespace: egui::Id::new(uuid::Uuid::new_v4()), game: None, profile_request: None, metadata: None, generation: 0, tx, rx,
            loading: false, media_loading: false, media: Vec::new(), selected_media: 0,
            tab: Tab::About, passes: Vec::new(), servers: Vec::new(),
            pass_cursor: None, server_cursor: None, pass_loaded: false, server_loaded: false, tab_loading: false,
            session: None, account_generation: 0, favorite: None, favorite_busy: false, error: None, offline }
    }

    pub fn scroll_id(&self) -> egui::Id { self.scroll_namespace }

    pub fn busy(&self) -> bool { self.loading || self.media_loading || self.tab_loading || self.favorite_busy }

    pub fn sync_session(&mut self, ctx: &egui::Context, session: Option<Arc<RobloxSession>>) {
        if matches!((&self.session, &session), (Some(a), Some(b)) if Arc::ptr_eq(a, b))
            || (self.session.is_none() && session.is_none()) { return }
        self.session = session;
        self.account_generation += 1;
        self.favorite = None;
        self.favorite_busy = false;
        if let Some(mut game) = self.game.clone() {
            game.name.clear();
            game.creator.clear();
            game.description.clear();
            game.genre.clear();
            game.place_id = 0;
            game.playing = None;
            game.rating = None;
            let tab = self.tab;
            self.open(ctx, game);
            self.tab = tab;
        }
    }

    pub fn open(&mut self, ctx: &egui::Context, game: Experience) {
        let generation = self.generation + 1;
        let previous_scroll = self.game.as_ref().filter(|previous| previous.universe_id == game.universe_id).map(|_| self.scroll_namespace);
        let (session, account_generation) = (self.session.clone(), self.account_generation);
        *self = Self::new(self.offline);
        if let Some(scroll) = previous_scroll { self.scroll_namespace = scroll; }
        self.generation = generation;
        self.session = session;
        self.account_generation = account_generation;
        let id = game.universe_id;
        self.game = Some(game);
        if self.offline { return }
        self.loading = true;
        self.media_loading = true;
        self.load_favorite(ctx, None);
        let (tx, ctx, session) = (self.tx.clone(), ctx.clone(), self.session.clone());
        std::thread::spawn(move || {
            let url = format!("https://games.roblox.com/v1/games?universeIds={id}");
            let result: Result<Data<Metadata>> = match session { Some(session) => session.get(&url), None => public_json(&url) };
            let metadata = result.and_then(|data| data.data.into_iter().find(|metadata| metadata.root_place_id > 0).ok_or("Experience not found.".into()));
            let _ = tx.send((generation, Event::Metadata(metadata)));
            ctx.request_repaint();
            let result = (|| {
                let groups: Data<MediaGroup> = public_json(&format!("https://thumbnails.roblox.com/v1/games/multiget/thumbnails?universeIds={id}&countPerUniverse=10&defaults=true&size=768x432&format=Png&isCircular=false"))?;
                let mut failed = false;
                for image in groups.data.into_iter().flat_map(|g| g.thumbnails) {
                    if image.state != "Completed" { continue }
                    if let Some(url) = image.image_url {
                        match crate::assets::image(&url) {
                            Ok(image) => { let _ = tx.send((generation, Event::Image(image))); ctx.request_repaint(); }
                            Err(_) => failed = true,
                        }
                    }
                }
                match failed { true => Err("Some experience images could not load. Use Refresh to retry.".into()), false => Ok(()) }
            })();
            let _ = tx.send((generation, Event::MediaDone(result)));
            ctx.request_repaint();
        });
    }

    fn load_favorite(&mut self, ctx: &egui::Context, value: Option<bool>) {
        let (Some(session), Some(game)) = (self.session.clone(), self.game.as_ref()) else { return };
        if self.offline || self.favorite_busy { return }
        self.favorite_busy = true;
        let (id, generation, account_generation, tx, ctx) = (game.universe_id, self.generation, self.account_generation, self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            #[derive(Deserialize)] #[serde(rename_all = "camelCase")] struct Favorite { is_favorited: bool }
            let url = format!("https://games.roblox.com/v1/games/{id}/favorites");
            let result = (|| {
                if let Some(value) = value { session.post(&url, &serde_json::json!({"isFavorited":value}))?; }
                let response: Favorite = session.get(&url)?;
                Ok(response.is_favorited)
            })();
            let _ = tx.send((generation, Event::Favorite(account_generation, result)));
            ctx.request_repaint();
        });
    }

    fn load_tab(&mut self, ctx: &egui::Context, more: bool) {
        let Some(game) = &self.game else { return };
        if self.offline || self.tab_loading || self.tab == Tab::About { return }
        if self.tab == Tab::Servers && game.place_id == 0 { return }
        if !more && match self.tab { Tab::Store => self.pass_loaded, Tab::Servers => self.server_loaded, _ => true } { return }
        self.tab_loading = true;
        let (universe, place, tab, tx, generation, ctx) = (game.universe_id, game.place_id, self.tab, self.tx.clone(), self.generation, ctx.clone());
        let cursor = match tab { Tab::Store => self.pass_cursor.clone(), _ => self.server_cursor.clone() };
        std::thread::spawn(move || {
            let event = match tab {
                Tab::Store => {
                    let mut url = url::Url::parse(&format!("https://apis.roblox.com/game-passes/v1/universes/{universe}/game-passes")).unwrap();
                    url.query_pairs_mut().append_pair("passView", "Full").append_pair("pageSize", "50");
                    if more && let Some(cursor) = cursor { url.query_pairs_mut().append_pair("pageToken", &cursor); }
                    Event::Passes(public_json(url.as_str()))
                }
                _ => {
                    let mut url = url::Url::parse(&format!("https://games.roblox.com/v1/games/{place}/servers/Public")).unwrap();
                    url.query_pairs_mut().append_pair("sortOrder", "Asc").append_pair("limit", "10").append_pair("excludeFullGames", "true");
                    if more && let Some(cursor) = cursor { url.query_pairs_mut().append_pair("cursor", &cursor); }
                    Event::Servers(public_json(url.as_str()))
                }
            };
            let _ = tx.send((generation, event));
            ctx.request_repaint();
        });
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((generation, event)) = self.rx.try_recv() {
            if generation != self.generation { continue }
            match event {
                Event::Metadata(result) => {
                    self.loading = false;
                    match result {
                        Ok(m) => {
                            if let Some(game) = &mut self.game {
                                game.place_id = m.root_place_id; game.name = m.name.clone(); game.description = m.description.clone().unwrap_or_default();
                                game.creator = m.creator.name.clone(); game.playing = Some(m.playing); game.genre = m.genre.clone().unwrap_or_default();
                            }
                            self.metadata = Some(m);
                            self.load_tab(ctx, false);
                        }
                        Err(error) => self.error = Some(error),
                    }
                }
                Event::Image(image) => self.media.push(ctx.load_texture(format!("detail-{generation}-{}", self.media.len()), image, egui::TextureOptions::LINEAR)),
                Event::MediaDone(result) => { self.media_loading = false; if let Err(error) = result { self.error = Some(error); } }
                Event::Passes(result) => {
                    self.tab_loading = false;
                    match result {
                        Ok(page) => { self.pass_loaded = true; self.pass_cursor = page.next_page_token.filter(|c| !c.is_empty()); for pass in page.game_passes { if !self.passes.iter().any(|p| p.id == pass.id) { self.passes.push(pass); } } }
                        Err(error) => self.error = Some(error),
                    }
                    if self.tab != Tab::Store { self.load_tab(ctx, false); }
                }
                Event::Servers(result) => {
                    self.tab_loading = false;
                    match result {
                        Ok(page) => { self.server_loaded = true; self.server_cursor = page.next_page_cursor.filter(|c| !c.is_empty()); for server in page.data { if !self.servers.iter().any(|s| s.id == server.id) { self.servers.push(server); } } }
                        Err(error) => self.error = Some(error),
                    }
                    if self.tab != Tab::Servers { self.load_tab(ctx, false); }
                }
                Event::Favorite(account_generation, result) => {
                    if account_generation != self.account_generation { continue }
                    self.favorite_busy = false;
                    match result { Ok(value) => self.favorite = Some(value), Err(error) => self.error = Some(error) }
                }
            }
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, icon: Option<&egui::TextureHandle>) -> (bool, bool) {
        let ctx = ui.ctx().clone();
        let mut back = false;
        let mut login = false;
        ui.horizontal(|ui| {
            if ui.button("‹  Back").clicked() { back = true; }
            if self.busy() { ui.spinner(); }
            if ui.add_enabled(!self.busy() && !self.offline, egui::Button::new("Refresh")).clicked()
                && let Some(game) = self.game.clone() { self.open(&ctx, game); }
        });
        let Some(game) = self.game.clone() else { return (back, login) };
        ui.add_space(14.0);
        let wide = ui.available_width() >= 850.0;
        if wide {
            let width = (ui.available_width() * 0.64).min(1100.0);
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(Vec2::new(width, width * 9.0 / 16.0), egui::Layout::top_down(egui::Align::Min), |ui| self.hero(ui, width));
                ui.add_space(12.0);
                let available = ui.available_width();
                ui.allocate_ui_with_layout(Vec2::new(available, 280.0), egui::Layout::top_down(egui::Align::Min), |ui| { login |= self.summary(ui, &game, icon); });
            });
        }
        if !wide {
            self.hero(ui, ui.available_width());
            ui.add_space(20.0);
            login |= self.summary(ui, &game, icon);
        }
        ui.add_space(22.0);
        ui.horizontal(|ui| {
            let width = ui.available_width() / 3.0;
            let font_size = match ui.available_width() < 300.0 { true => 16.0, false => 18.0 };
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.spacing_mut().button_padding.x = 4.0;
            for (tab, name) in [(Tab::About, "About"), (Tab::Store, "Store"), (Tab::Servers, "Servers")] {
                let color = match self.tab == tab { true => style::colors(ui.ctx()).text, false => style::colors(ui.ctx()).muted };
                let response = ui.add_sized([width, 42.0], egui::Button::new(bold(name, font_size).color(color)).frame(false));
                if response.clicked() { self.tab = tab; self.error = None; self.load_tab(&ctx, false); }
                if self.tab == tab { ui.painter().line_segment([response.rect.left_bottom(), response.rect.right_bottom()], egui::Stroke::new(2.0, style::colors(ui.ctx()).text)); }
            }
        });
        ui.separator();
        match self.tab {
            Tab::About => {
                ui.label(bold("Description", 22.0));
                ui.label(&game.description);
                ui.add_space(22.0);
                if let Some(m) = &self.metadata {
                    let stats = [("Active", crate::catalog::compact(m.playing)), ("Favorites", crate::catalog::compact(m.favorited_count)),
                        ("Visits", crate::catalog::compact(m.visits)), ("Server Size", m.max_players.to_string()),
                        ("Created", m.created.split('T').next().unwrap_or(&m.created).to_owned()),
                        ("Updated", m.updated.split('T').next().unwrap_or(&m.updated).to_owned()), ("Genre", m.genre.clone().unwrap_or_default())];
                    ui.horizontal_wrapped(|ui| {
                        for (label, value) in stats {
                            ui.allocate_ui(Vec2::new(130.0, 64.0), |ui| { ui.label(RichText::new(label).color(style::colors(ui.ctx()).muted)); ui.label(bold(value, 18.0)); });
                        }
                    });
                }
            }
            Tab::Store => {
                ui.label(bold("Passes", 22.0));
                for pass in &self.passes {
                    egui::Frame::new().fill(style::colors(ui.ctx()).hover).corner_radius(8).inner_margin(12).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.label(bold(&pass.name, 17.0));
                            let price = match (pass.is_for_sale, pass.price) { (true, Some(price)) => format!("R$ {price}"), _ => "Off Sale".into() };
                            ui.label(RichText::new(price).color(style::colors(ui.ctx()).muted));
                            if ui.button("View ↗").clicked() { ctx.open_url(egui::OpenUrl::new_tab(format!("https://www.roblox.com/game-pass/{}", pass.id))); }
                        });
                    });
                }
                if self.pass_loaded && self.passes.is_empty() { ui.label("No passes available"); }
                if self.pass_cursor.is_some() && ui.add_enabled(!self.tab_loading, egui::Button::new("Load more passes")).clicked() { self.load_tab(&ctx, true); }
            }
            Tab::Servers => {
                ui.label(bold("Other Servers", 22.0));
                for server in &self.servers {
                    egui::Frame::new().fill(style::colors(ui.ctx()).hover).corner_radius(8).inner_margin(12).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.label(bold(format!("{} of {} players", server.playing, server.max_players), 18.0));
                            if let Some(ping) = server.ping { ui.label(RichText::new(format!("{ping} ms")).color(style::colors(ui.ctx()).muted)); }
                            ui.add_enabled(false, egui::Button::new("Join")).on_disabled_hover_text("Unavailable.");
                        });
                    });
                }
                if self.server_loaded && self.servers.is_empty() { ui.label("No available servers"); }
                if self.server_cursor.is_some() && ui.add_enabled(!self.tab_loading, egui::Button::new("Load more servers")).clicked() { self.load_tab(&ctx, true); }
            }
        }
        if self.tab_loading { ui.spinner(); }
        if let Some(error) = &self.error {
            ui.label(RichText::new(error).color(egui::Color32::from_rgb(255, 174, 150)));
            if ui.add_enabled(!self.busy() && !self.offline, egui::Button::new("Retry")).clicked() {
                if self.tab == Tab::About && let Some(game) = self.game.clone() { self.open(&ctx, game); }
                if self.tab != Tab::About { self.pass_loaded = false; self.server_loaded = false; self.load_tab(&ctx, false); }
            }
        }
        (back, login)
    }

    fn hero(&mut self, ui: &mut egui::Ui, width: f32) {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, width * 9.0 / 16.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, 12, style::colors(ui.ctx()).hover);
        if let Some(texture) = self.media.get(self.selected_media) { egui::Image::new(texture).corner_radius(12).paint_at(ui, rect); }
        if self.media.is_empty() { style::logo(ui.painter(), rect.center(), rect.height() * 0.25, style::colors(ui.ctx()).hover); }
        if self.media.is_empty() && self.media_loading { egui::Spinner::new().paint_at(ui, egui::Rect::from_center_size(rect.center(), Vec2::splat(28.0))); }
        if self.media.len() > 1 {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if ui.button("‹").clicked() { self.selected_media = (self.selected_media + self.media.len() - 1) % self.media.len(); }
                let visible = (((width - 76.0) / 22.0).floor().max(1.0) as usize).min(self.media.len());
                let start = self.selected_media.saturating_sub(visible / 2).min(self.media.len() - visible);
                for i in start..start + visible {
                    let (dot, response) = ui.allocate_exact_size(Vec2::new(16.0, ui.spacing().interact_size.y), egui::Sense::click());
                    let (radius, color) = match i == self.selected_media { true => (4.5, style::colors(ui.ctx()).text), false => (3.0, style::colors(ui.ctx()).muted) };
                    ui.painter().circle_filled(dot.center(), radius, color);
                    if response.clicked() { self.selected_media = i; }
                    response.on_hover_text(format!("Image {}", i + 1)).on_hover_cursor(egui::CursorIcon::PointingHand);
                }
                if ui.button("›").clicked() { self.selected_media = (self.selected_media + 1) % self.media.len(); }
            });
        }
    }

    fn summary(&mut self, ui: &mut egui::Ui, game: &Experience, icon: Option<&egui::TextureHandle>) -> bool {
        let mut login = false;
        if let Some(icon) = icon { ui.image((icon.id(), Vec2::splat(84.0))); }
        ui.label(bold(&game.name, 30.0));
        if let Some(m) = &self.metadata {
            let creator_label = format!("By {}", m.creator.name);
            let response = match m.creator.kind.as_str() {
                "User" => ui.link(&creator_label),
                "Group" => ui.hyperlink_to(&creator_label, format!("https://www.roblox.com/communities/{}", m.creator.id)),
                _ => ui.label(&creator_label),
            };
            if matches!(m.creator.kind.as_str(), "User" | "Group") {
                // Selectable-text painting replaces egui's Link role; restore it after painting.
                response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Link, ui.is_enabled(), &creator_label));
            }
            if m.creator.kind == "User" && response.clicked() { self.profile_request = Some(m.creator.id); }
        }
        if self.metadata.is_none() { ui.label(RichText::new(format!("By {}", game.creator)).color(style::colors(ui.ctx()).muted)); }
        ui.add_space(16.0);
        ui.add_enabled(false, egui::Button::new(bold("Play", 20.0).color(style::TEXT)).fill(BLUE).min_size(Vec2::new(ui.available_width(), 52.0)))
            .on_disabled_hover_text("Unavailable.");
        ui.horizontal_wrapped(|ui| {
            let favorite = match self.favorite { Some(true) => "★ Favorited", _ => "☆ Favorite" };
            if ui.add_enabled(!self.favorite_busy && !self.offline, egui::Button::new(favorite)).clicked() {
                if self.session.is_none() { login = true; }
                if self.session.is_some() { self.load_favorite(ui.ctx(), self.favorite.map(|value| !value)); }
            }
            let rating = game.rating.map(|n| format!("{n}%")).unwrap_or_else(|| "—".into());
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
            style::icon(ui.painter(), rect, "like", style::colors(ui.ctx()).muted);
            ui.label(RichText::new(rating).color(style::colors(ui.ctx()).muted));
        });
        if ui.add_enabled(game.place_id > 0, egui::Button::new("View on Roblox ↗")).clicked() { ui.ctx().open_url(egui::OpenUrl::new_tab(game.url())); }
        login
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn account_changes_drop_private_metadata_but_keep_the_game_route_tab_and_scroll() {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/identity", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&stream);
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" { break; }
            }
            let body = r#"{"id":7,"name":"test","displayName":"Test"}"#;
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        });
        let session = RobloxSession::validate_at("local-test-session", &url).unwrap();
        server.join().unwrap();
        let ctx = egui::Context::default();
        let mut details = Details::new(true);
        details.session = Some(session);
        details.open(&ctx, crate::catalog::test_experiences().remove(0));
        details.metadata = Some(Metadata {
            root_place_id: 10, name: "Account-only title".into(), description: Some("Account-only description".into()),
            creator: Creator { id: 7, name: "Account-only creator".into(), kind: "User".into() },
            playing: 0, visits: 0, max_players: 10, favorited_count: 0,
            created: "2024-01-01T00:00:00Z".into(), updated: "2024-01-01T00:00:00Z".into(), genre: None,
        });
        details.tab = Tab::Servers;
        details.server_loaded = true;
        details.server_cursor = Some("account-specific-cursor".into());
        details.servers.push(Server { id: "account-specific-server".into(), max_players: 10, playing: 1, ping: None });
        details.favorite = Some(true);
        let universe = details.game.as_ref().unwrap().universe_id;
        let scroll = details.scroll_id();
        let previous = details.tx.clone();
        let generation = details.generation;
        details.sync_session(&ctx, None);
        assert!(details.session.is_none());
        assert!(details.metadata.is_none());
        assert!(details.servers.is_empty());
        assert!(details.server_cursor.is_none());
        assert!(!details.server_loaded);
        assert!(details.favorite.is_none());
        assert_eq!(details.tab, Tab::Servers);
        assert_eq!(details.scroll_id(), scroll);
        let game = details.game.as_ref().unwrap();
        assert_eq!(game.universe_id, universe);
        assert!(game.name.is_empty() && game.creator.is_empty() && game.description.is_empty());
        assert_eq!(game.place_id, 0);
        assert!(previous.send((generation, Event::Favorite(0, Ok(true)))).is_err());
    }

    #[cfg(not(target_os = "android"))]
    #[test]
    fn creator_links_retain_link_roles_after_selectable_text_rendering() {
        for kind in ["User", "Group"] {
            let ctx = egui::Context::default();
            crate::style::install(&ctx);
            ctx.enable_accesskit();
            let mut details = Details::new(true);
            details.open(&ctx, crate::catalog::test_experiences().remove(0));
            details.metadata = Some(Metadata {
                root_place_id: 10, name: "Experience".into(), description: None,
                creator: Creator { id: 1, name: "Roblox".into(), kind: kind.into() },
                playing: 0, visits: 0, max_players: 10, favorited_count: 0,
                created: "2024-01-01".into(), updated: "2024-01-01".into(), genre: None,
            });
            let mut output = ctx.run_ui(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(700.0, 1000.0))),
                ..Default::default()
            }, |ui| { details.show(ui, None); });
            output.textures_delta.clear();
            let tree = output.platform_output.accesskit_update.unwrap();
            let (_, creator) = tree.nodes.iter().find(|(_, node)| node.label() == Some("By Roblox") || node.value() == Some("By Roblox")).unwrap();
            assert_eq!(creator.role(), egui::accesskit::Role::Link, "{kind} creator lost its link semantics");
            assert!(creator.supports_action(egui::accesskit::Action::Click));
        }
    }

    #[test]
    fn nullable_description_keeps_detail_metadata_creator_and_tabs_available() {
        let ctx = egui::Context::default();
        let mut details = Details::new(true);
        details.open(&ctx, crate::catalog::test_experiences().remove(0));
        let metadata: Metadata = crate::diagnostics::decode(serde_json::json!({
            "rootPlaceId":10,"name":"Without description","description":null,
            "creator":{"id":1,"name":"Creator","type":"User"},
            "playing":0,"visits":0,"maxPlayers":50,"favoritedCount":0,
            "created":"2024-01-01T00:00:00Z","updated":"2024-01-01T00:00:00Z","genre":null
        }), "https://games.roblox.com/v1/games").unwrap();
        details.tx.send((details.generation, Event::Metadata(Ok(metadata)))).unwrap();
        details.poll(&ctx);
        assert!(details.game.as_ref().unwrap().description.is_empty());
        assert!(details.game.as_ref().unwrap().genre.is_empty());
        assert_eq!(details.game.as_ref().unwrap().place_id, 10);
        assert_eq!(details.metadata.as_ref().unwrap().creator.id, 1);
        assert!(details.error.is_none());
        assert!(!details.loading);
    }

    #[test]
    fn user_creator_opens_internal_profile_and_restores_loaded_detail_state() {
        let ctx = egui::Context::default();
        crate::style::install(&ctx);
        let mut app = crate::ClientApp::new(&ctx, crate::LaunchOptions { offline: true, ..Default::default() });
        app.home.games = crate::catalog::test_experiences();
        app.open_profile(&ctx, 156);
        let profile_scroll = app.profile.scroll_id();
        app.open_experience(&ctx, app.home.games[0].universe_id);
        let scroll = app.details.scroll_id();
        let game = app.details.game.as_ref().unwrap().clone();
        app.details.metadata = Some(Metadata {
            root_place_id: game.place_id, name: game.name.clone(), description: Some("Description".into()),
            creator: Creator { id: 1, name: "Roblox".into(), kind: "User".into() }, playing: 1, visits: 2,
            max_players: 10, favorited_count: 3, created: "2020-01-01".into(), updated: "2026-01-01".into(), genre: Some("Adventure".into()),
        });
        app.details.tab = Tab::Servers;
        app.details.server_loaded = true;
        app.details.server_cursor = Some("next".into());
        app.details.servers.push(Server { id: "server".into(), max_players: 10, playing: 1, ping: Some(42) });
        app.details.media = vec![ctx.load_texture("first", egui::ColorImage::filled([2, 2], BLUE), Default::default()),
            ctx.load_texture("second", egui::ColorImage::filled([2, 2], crate::style::TEXT), Default::default())];
        app.details.selected_media = 1;
        let tx = app.details.tx.clone();
        let generation = app.details.generation;
        crate::tests::click_text(&mut app, &ctx, "By Roblox");
        assert!(app.page == crate::Page::Profile);
        assert_eq!(app.profile.user_id(), Some(1));
        tx.send((generation, Event::Image(egui::ColorImage::filled([2, 2], BLUE)))).unwrap();
        app.poll(&ctx);
        crate::tests::click_text(&mut app, &ctx, "‹ Back");
        assert!(app.page == crate::Page::Experience);
        assert_eq!(app.details.scroll_id(), scroll);
        assert_eq!(app.details.game.as_ref().unwrap().universe_id, game.universe_id);
        assert_eq!(app.details.tab, Tab::Servers);
        assert_eq!(app.details.selected_media, 1);
        assert_eq!(app.details.media.len(), 3);
        assert_eq!(app.details.server_cursor.as_deref(), Some("next"));
        assert_eq!(app.details.servers[0].id, "server");
        assert_eq!(app.profile.scroll_id(), profile_scroll);
        assert!(app.details.profile_request.is_none());
        app.details.open(&ctx, game);
        assert_eq!(app.details.scroll_id(), scroll);
        app.details.open(&ctx, app.home.games[1].clone());
        assert_ne!(app.details.scroll_id(), scroll);
    }

    #[test]
    fn previous_experience_events_cannot_replace_new_page() {
        let ctx = egui::Context::default();
        let mut details = Details::new(true);
        details.open(&ctx, crate::catalog::test_experiences()[0].clone());
        let old = details.generation;
        details.open(&ctx, crate::catalog::test_experiences()[1].clone());
        details.tx.send((old, Event::Image(egui::ColorImage::filled([2, 2], crate::style::TEXT)))).unwrap();
        details.poll(&ctx);
        assert!(details.media.is_empty());
        assert_eq!(details.game.as_ref().unwrap().name, "Blox Fruits");
    }
    #[test]
    fn loading_spinner_keeps_the_hero_footer_at_the_saved_image_position() {
        let mut footers = Vec::new();
        for loaded in [false, true] {
            let ctx = egui::Context::default();
            crate::style::install(&ctx);
            let mut details = Details::new(true);
            details.media_loading = !loaded;
            if loaded {
                details.media.push(ctx.load_texture("hero", egui::ColorImage::filled([16, 9], HOVER), Default::default()));
            }
            let mut output = ctx.run_ui(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(700.0, 1000.0))), ..Default::default()
            }, |ui| {
                let top = ui.next_widget_position().y;
                details.hero(ui, 572.0);
                let footer = ui.button("Servers").rect;
                assert!(footer.top() >= top + 572.0 * 9.0 / 16.0, "loading overlay rewound the hero footer: {footer:?}");
                footers.push(footer);
            });
            output.textures_delta.clear();
        }
        assert_eq!(footers[0], footers[1]);
    }

    #[test]
    fn gallery_and_summary_stay_within_narrow_content_width() {
        for width in [240.0, 328.0, 600.0, 1288.0] {
            let ctx = egui::Context::default();
            crate::style::install(&ctx);
            let mut details = Details::new(true);
            details.open(&ctx, crate::catalog::test_experiences()[0].clone());
            let image = ctx.load_texture("gallery", egui::ColorImage::filled([16, 9], HOVER), Default::default());
            details.media = vec![image; 10];
            let mut output = ctx.run_ui(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(width, 1400.0))), ..Default::default()
            }, |ui| {
                let right = ui.max_rect().right();
                details.show(ui, None);
                assert!(ui.min_rect().right() <= right + 0.5, "content overflow at width {width}: {:?}", ui.min_rect());
            });
            output.textures_delta.clear();
        }
    }
    #[test]
    #[ignore = "read-only experience metadata/media/store/server contracts"]
    fn live_experience_contracts() {
        let data: Data<Metadata> = public_json("https://games.roblox.com/v1/games?universeIds=1686885941").unwrap();
        assert!(data.data[0].max_players > 0);
        let passes: PassPage = public_json("https://apis.roblox.com/game-passes/v1/universes/1686885941/game-passes?passView=Full&pageSize=50").unwrap();
        assert!(!passes.game_passes.is_empty());
        let _: ServerPage = public_json("https://games.roblox.com/v1/games/4924922222/servers/Public?sortOrder=Asc&limit=10&excludeFullGames=true").unwrap();
    }
}
