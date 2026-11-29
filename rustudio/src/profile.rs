use std::sync::{Arc, mpsc};

use egui::{RichText, Vec2};
use serde::Deserialize;

use crate::account::{Result, RobloxSession};
use crate::avatar_api::public_json;
use crate::{catalog, connections_api, style};
use crate::connections_api::{PeoplePage, Person, SocialList};
use std::collections::HashMap;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Tab { About, Creations, People(SocialList) }

pub(crate) enum Action { Back, Avatar(u64), Experience(u64), Profile(u64), Login }

enum Event {
    Identity(Result<Identity>),
    Count(usize, Result<u64>),
    Portrait(Option<egui::ColorImage>),
    Creations(Result<CreationPage>),
    People(u64, Result<PeoplePage>),
    PeopleImages(u64, Vec<(u64, egui::ColorImage)>),
}

pub(crate) struct Profile {
    scroll_namespace: egui::Id,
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
    session: Option<Arc<RobloxSession>>,
    social_return: Tab,
    people_generation: u64,
    people: Vec<Person>,
    people_cursor: Option<String>,
    people_loading: bool,
    people_requested: bool,
    people_error: Option<String>,
    people_images_loading: usize,
    people_textures: HashMap<u64, egui::TextureHandle>,
    tx: mpsc::Sender<Event>,
    rx: mpsc::Receiver<Event>,
    offline: bool,
}

impl Profile {
    pub fn new(offline: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            scroll_namespace: egui::Id::new(uuid::Uuid::new_v4()),
            user: None, identity: None, counts: [None; 3], counts_loading: 0, portrait: None,
            loading: false, portrait_loading: false, tab: Tab::About, errors: Vec::new(),
            creations: catalog::Feed::new(offline), creations_requested: false,
            creations_loading: false, creations_error: None, cursor: None,
            session: None, social_return: Tab::About, people_generation: 0, people: Vec::new(),
            people_cursor: None, people_loading: false, people_requested: false, people_error: None,
            people_images_loading: 0, people_textures: HashMap::new(),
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
        self.people_loading || self.people_images_loading > 0 || self.loading || self.counts_loading > 0 || self.portrait_loading || self.creations_loading || self.creations.pending_images > 0
    }

    pub fn user_id(&self) -> Option<u64> { self.user }

    pub fn scroll_id(&self) -> egui::Id {
        let generation = match self.tab { Tab::People(_) => self.people_generation, _ => 0 };
        self.scroll_namespace.with((self.tab, generation))
    }

    fn reset_people(&mut self) {
        self.people_generation += 1;
        self.people.clear();
        self.people_cursor = None;
        self.people_loading = false;
        self.people_requested = false;
        self.people_error = None;
        self.people_images_loading = 0;
        self.people_textures.clear();
    }

    pub fn sync_session(&mut self, session: Option<Arc<RobloxSession>>) {
        if matches!((&self.session, &session), (Some(current), Some(next)) if Arc::ptr_eq(current, next))
            || (self.session.is_none() && session.is_none()) { return; }
        self.session = session;
        self.reset_people();
    }

    pub fn open_social(&mut self, list: SocialList) {
        if self.tab == Tab::People(list) { return; }
        if !matches!(self.tab, Tab::People(_)) { self.social_return = self.tab; }
        self.tab = Tab::People(list);
        self.reset_people();
    }

    pub fn close_social(&mut self) -> bool {
        if !matches!(self.tab, Tab::People(_)) { return false; }
        self.tab = self.social_return;
        true
    }

    fn load_people(&mut self, ctx: &egui::Context) {
        let (Some(session), Some(user), Tab::People(list)) = (self.session.clone(), self.user, self.tab) else { return; };
        if self.offline || self.people_loading { return; }
        self.people_loading = true;
        self.people_requested = true;
        self.people_error = None;
        let (tx, generation, cursor, ctx) = (self.tx.clone(), self.people_generation, self.people_cursor.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = connections_api::social_page(&session, user, list, cursor.as_deref());
            let _ = tx.send(Event::People(generation, result));
            ctx.request_repaint();
        });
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
                Event::People(generation, result) => {
                    if generation != self.people_generation { continue; }
                    self.people_loading = false;
                    match result {
                        Ok(page) => {
                            self.people_cursor = page.next_page_cursor.filter(|cursor| !cursor.is_empty());
                            let mut ids = Vec::new();
                            for person in page.data {
                                if self.people.iter().any(|existing| existing.id == person.id) { continue; }
                                ids.push(person.id);
                                self.people.push(person);
                            }
                            if !ids.is_empty() && !self.offline {
                                self.people_images_loading += 1;
                                let (tx, ctx) = (self.tx.clone(), ctx.clone());
                                std::thread::spawn(move || {
                                    let _ = tx.send(Event::PeopleImages(generation, connections_api::headshots(&ids, 150)));
                                    ctx.request_repaint();
                                });
                            }
                        }
                        Err(error) => self.people_error = Some(error),
                    }
                }
                Event::PeopleImages(generation, images) => {
                    if generation != self.people_generation { continue; }
                    self.people_images_loading -= 1;
                    for (id, image) in images {
                        self.people_textures.insert(id, ctx.load_texture(format!("profile-person-{id}"), image, Default::default()));
                    }
                }
            }
        }
        self.creations.poll(ctx);
    }

    fn show_people(&mut self, ui: &mut egui::Ui, list: SocialList) -> Option<Action> {
        ui.label(style::bold(list.label(), 22.0));
        if self.session.is_none() {
            ui.label(format!("Log in to view {}.", list.label().to_lowercase()));
            return ui.button("Log In").clicked().then_some(Action::Login);
        }
        if !self.people_requested { self.load_people(ui.ctx()); }
        if let Some(error) = &self.people_error {
            ui.colored_label(ui.visuals().error_fg_color, error);
            if ui.add_enabled(!self.offline, egui::Button::new("Retry")).clicked() { self.load_people(ui.ctx()); }
        }
        let mut action = None;
        for person in &self.people {
            egui::Frame::new().fill(style::colors(ui.ctx()).surface).corner_radius(8).inner_margin(12).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (rect, response) = ui.allocate_exact_size(Vec2::splat(64.0), egui::Sense::click());
                    ui.painter().circle_filled(rect.center(), 32.0, style::colors(ui.ctx()).hover);
                    if let Some(texture) = self.people_textures.get(&person.id) {
                        egui::Image::new(texture).corner_radius(32).paint_at(ui, rect);
                    }
                    if !self.people_textures.contains_key(&person.id) {
                        style::icon(ui.painter(), rect.shrink(16.0), "avatar", style::colors(ui.ctx()).muted);
                    }
                    if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { action = Some(Action::Profile(person.id)); }
                    ui.vertical(|ui| {
                        if ui.add(egui::Button::new(style::bold(&person.display_name, 18.0)).frame(false)).clicked() { action = Some(Action::Profile(person.id)); }
                        ui.label(RichText::new(format!("@{}", person.name)).color(style::colors(ui.ctx()).muted));
                    });
                });
            });
        }
        if self.people_loading { ui.spinner(); }
        if self.people_requested && self.people.is_empty() && !self.people_loading && self.people_error.is_none() {
            ui.label(match list {
                SocialList::Connections => "No connections.",
                SocialList::Followers => "No followers.",
                SocialList::Following => "Not following anyone.",
            });
        }
        if self.people_cursor.is_some()
            && ui.add_enabled(!self.people_loading && !self.offline, egui::Button::new("Load more")).clicked() {
            self.load_people(ui.ctx());
        }
        action
    }

    pub fn show(&mut self, ui: &mut egui::Ui, session: Option<&Arc<RobloxSession>>) -> Option<Action> {
        let mut action = None;
        ui.horizontal(|ui| {
            if ui.button("‹ Back").clicked() { action = Some(Action::Back); }
            if ui.add_enabled(!self.offline && !self.loading, egui::Button::new("Refresh")).clicked() {
                match self.tab {
                    Tab::People(_) => self.reset_people(),
                    _ => if let Some(user) = self.user { self.open(ui.ctx(), user); },
                }
            }
        });
        ui.add_space(20.0);
        if self.loading { ui.spinner(); }
        if self.offline { ui.label("You're offline."); }
        for error in &self.errors { ui.colored_label(ui.visuals().error_fg_color, error); }
        let mut social = None;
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
                    for (index, list) in SocialList::ALL.into_iter().enumerate() {
                        let count = self.counts[index].map(|count| count.to_string()).unwrap_or_else(|| "—".into());
                        if ui.add(egui::Button::new(format!("{count} {}", list.label())).frame(false)).clicked() { social = Some(list); }
                    }
                });
                ui.add_space(8.0);
                let own = session.is_some_and(|session| session.profile.id == identity.id);
                if ui.button(if own { "Edit Avatar" } else { "View Avatar" }).clicked() { action = Some(Action::Avatar(identity.id)); }
            });
        });
        if identity.is_banned { return action; }
        if let Some(list) = social { self.open_social(list); }
        ui.add_space(24.0);
        ui.horizontal(|ui| {
            if ui.selectable_label(self.tab == Tab::About, "About").clicked() { self.tab = Tab::About; }
            if ui.selectable_label(self.tab == Tab::Creations, "Creations").clicked() { self.tab = Tab::Creations; }
        });
        ui.separator();
        if let Tab::People(list) = self.tab { return self.show_people(ui, list).or(action); }
        if self.tab == Tab::About {
            let identity = self.identity.as_ref().unwrap();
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

    fn identity() -> Identity {
        Identity {
            id: 1, name: "Roblox".into(), display_name: "Roblox".into(),
            description: "Welcome to the Roblox profile!".into(), created: "2006-02-27T21:06:40.3Z".into(),
            is_banned: false, has_verified_badge: true,
        }
    }

    fn profile_frame(profile: &mut Profile, ctx: &egui::Context, width: f32, events: Vec<egui::Event>) -> (Option<Action>, egui::FullOutput) {
        let mut action = None;
        let mut output = ctx.run_ui(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(width, 1000.0))),
            events,
            ..Default::default()
        }, |ui| { action = profile.show(ui, None); });
        assert!(output.platform_output.commands.iter().all(|command| !matches!(command, egui::OutputCommand::OpenUrl(_))));
        output.textures_delta.clear();
        (action, output)
    }

    fn click_profile(profile: &mut Profile, ctx: &egui::Context, width: f32, label: &str) -> Option<Action> {
        let (_, output) = profile_frame(profile, ctx, width, Vec::new());
        let position = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == label => Some(text.pos + text.galley.size() / 2.0),
            _ => None,
        }).unwrap_or_else(|| panic!("Missing profile control: {label}"));
        let events = |pressed| vec![egui::Event::PointerMoved(position), egui::Event::PointerButton {
            pos: position, button: egui::PointerButton::Primary, pressed, modifiers: Default::default(),
        }];
        profile_frame(profile, ctx, width, events(true));
        profile_frame(profile, ctx, width, events(false)).0
    }

    fn test_session() -> Arc<RobloxSession> {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/account", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&stream);
            loop {
                let mut line = String::new();
                assert!(reader.read_line(&mut line).unwrap() > 0);
                if line == "\r\n" { break; }
            }
            let body = r#"{"id":7,"name":"test","displayName":"Test"}"#;
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        });
        let session = RobloxSession::validate_at("profile-test-session", &address).unwrap();
        server.join().unwrap();
        session
    }

    #[test]
    fn social_pages_keep_server_order_and_reject_late_account_or_list_results() {
        let ctx = egui::Context::default();
        crate::style::install(&ctx);
        let mut profile = Profile::new(true);
        profile.open(&ctx, 1);
        profile.sync_session(Some(test_session()));
        profile.tab = Tab::Creations;
        profile.open_social(SocialList::Followers);
        let generation = profile.people_generation;
        let page = |ids: &[u64], cursor| Ok(PeoplePage {
            data: ids.iter().map(|id| Person { id: *id, name: format!("user{id}"), display_name: format!("Person {id}") }).collect(),
            next_page_cursor: cursor,
        });
        profile.tx.send(Event::People(generation, page(&[42, 8], Some("next +/=".into())))).unwrap();
        profile.poll(&ctx);
        profile.tx.send(Event::People(generation, page(&[8, 19], None))).unwrap();
        profile.poll(&ctx);
        assert_eq!(profile.people.iter().map(|person| person.id).collect::<Vec<_>>(), [42, 8, 19]);
        assert!(profile.people_cursor.is_none());
        let scroll = profile.scroll_id();
        profile.sync_session(Some(test_session()));
        assert_ne!(scroll, profile.scroll_id());
        profile.tx.send(Event::People(generation, page(&[42], Some("old".into())))).unwrap();
        profile.tx.send(Event::PeopleImages(generation, vec![(42, egui::ColorImage::filled([1, 1], egui::Color32::RED))])).unwrap();
        profile.poll(&ctx);
        assert!(profile.people.is_empty());
        assert!(profile.people_textures.is_empty());
        assert!(profile.people_cursor.is_none());
        assert!(!profile.people_requested);
        profile.open_social(SocialList::Following);
        profile.tx.send(Event::People(generation, Err("Old account failure".into()))).unwrap();
        profile.poll(&ctx);
        assert!(profile.people_error.is_none());
        profile.identity = Some(identity());
        profile.people_requested = true;
        profile.people_loading = true;
        let (_, output) = profile_frame(&mut profile, &ctx, 700.0, Vec::new());
        let texts = |output: &egui::FullOutput| output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(text.galley.text()),
            _ => None,
        }).collect::<Vec<_>>().join("\n");
        assert!(!texts(&output).contains("Not following anyone."));
        assert!(profile.busy());
        profile.people_loading = false;
        let (_, output) = profile_frame(&mut profile, &ctx, 700.0, Vec::new());
        assert!(texts(&output).contains("Not following anyone."));
        profile.tx.send(Event::People(profile.people_generation, Err("Roblox returned HTTP 403.".into()))).unwrap();
        profile.poll(&ctx);
        let (_, output) = profile_frame(&mut profile, &ctx, 700.0, Vec::new());
        assert!(texts(&output).contains("Roblox returned HTTP 403."));
        assert!(texts(&output).contains("Retry"));
        assert!(!texts(&output).contains("Not following anyone."));
        assert!(profile.close_social());
        assert!(profile.tab == Tab::Creations);
        profile.sync_session(None);
        assert!(profile.session.is_none());
        assert!(profile.people.is_empty());
    }

    #[test]
    fn nested_profile_back_restores_the_social_list_and_its_scroll_position() {
        let ctx = egui::Context::default();
        let mut app = crate::ClientApp::new(&ctx, crate::LaunchOptions { offline: true, ..Default::default() });
        app.account.session = Some(test_session());
        app.go(crate::Page::Connections);
        app.open_profile(&ctx, 1);
        app.profile.identity = Some(identity());
        app.profile.sync_session(app.account.session.clone());
        app.profile.open_social(SocialList::Followers);
        app.profile.people_requested = true;
        app.profile.people = (10..60).map(|id| Person { id, name: format!("user{id}"), display_name: format!("Person {id}") }).collect();
        let original_scroll = app.profile.scroll_id();
        let frame = |app: &mut crate::ClientApp, events| {
            let mut output = ctx.run_ui(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(700.0, 1000.0))),
                events,
                ..Default::default()
            }, |ui| app.render(ui));
            output.textures_delta.clear();
            output
        };
        frame(&mut app, Vec::new());
        frame(&mut app, vec![egui::Event::PointerMoved(egui::pos2(500.0, 700.0)), egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -800.0), modifiers: Default::default(),
            phase: egui::TouchPhase::Move,
        }]);
        for _ in 0..30 { frame(&mut app, Vec::new()); }
        let output = frame(&mut app, Vec::new());
        let (label, position) = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text().starts_with("Person ") && (150.0..850.0).contains(&text.pos.y) => {
                Some((text.galley.text().to_owned(), text.pos + text.galley.size() / 2.0))
            }
            _ => None,
        }).unwrap();
        for pressed in [true, false] {
            frame(&mut app, vec![egui::Event::PointerMoved(position), egui::Event::PointerButton {
                pos: position, button: egui::PointerButton::Primary, pressed, modifiers: Default::default(),
            }]);
        }
        assert_eq!(app.profile.user_id(), Some(label.strip_prefix("Person ").unwrap().parse().unwrap()));
        assert_eq!(app.profile_history.len(), 1);
        assert_ne!(app.profile.scroll_id(), original_scroll);
        frame(&mut app, vec![egui::Event::Key {
            key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default(),
        }]);
        let output = frame(&mut app, Vec::new());
        assert_eq!(app.profile.user_id(), Some(1));
        assert!(app.profile.tab == Tab::People(SocialList::Followers));
        assert_eq!(app.profile.scroll_id(), original_scroll);
        let restored = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == label => Some(text.pos + text.galley.size() / 2.0),
            _ => None,
        }).unwrap();
        assert!((restored.y - position.y).abs() < 1.0, "List moved from {position:?} to {restored:?}");
        assert_eq!(app.profile.people.len(), 50);
        app.open_profile(&ctx, 99);
        app.account.session = None;
        app.poll(&ctx);
        app.back_profile();
        assert_eq!(app.profile.user_id(), Some(1));
        assert!(app.profile.tab == Tab::People(SocialList::Followers));
        assert!(app.profile.people.is_empty());
        assert!(app.profile.session.is_none());
        assert_ne!(app.profile.scroll_id(), original_scroll);
        app.back_profile();
        assert!(app.profile.tab == Tab::About);
        app.back_profile();
        assert_eq!(app.page, crate::Page::Connections);
    }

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
        profile.identity = Some(identity());
        for width in [480.0, 700.0, 1440.0] {
            for theme in [egui::ThemePreference::Dark, egui::ThemePreference::Light] {
                ctx.set_theme(theme);
                assert!(matches!(click_profile(&mut profile, &ctx, width, "View Avatar"), Some(Action::Avatar(1))));
            }
        }
    }

    #[test]
    fn social_counts_open_login_without_claiming_anonymous_lists_are_empty() {
        for width in [480.0, 700.0, 1440.0] {
            for theme in [egui::ThemePreference::Dark, egui::ThemePreference::Light] {
                let ctx = egui::Context::default();
                crate::style::install(&ctx);
                ctx.set_theme(theme);
                let mut profile = Profile::new(true);
                profile.open(&ctx, 1);
                profile.identity = Some(identity());
                for list in SocialList::ALL {
                    click_profile(&mut profile, &ctx, width, &format!("— {}", list.label()));
                    assert!(profile.tab == Tab::People(list));
                    assert!(!profile.people_requested);
                    let (_, output) = profile_frame(&mut profile, &ctx, width, Vec::new());
                    let text = output.shapes.iter().filter_map(|shape| match &shape.shape {
                        egui::Shape::Text(text) => Some(text.galley.text()),
                        _ => None,
                    }).collect::<Vec<_>>().join("\n");
                    assert!(text.contains(&format!("Log in to view {}.", list.label().to_lowercase())));
                    assert!(!text.contains("No connections."));
                    assert!(!text.contains("No followers."));
                    assert!(!text.contains("Not following anyone."));
                    assert!(matches!(click_profile(&mut profile, &ctx, width, "Log In"), Some(Action::Login)));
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
