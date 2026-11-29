use std::collections::{HashMap, HashSet};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};
use egui::{Color32, RichText, Vec2};
use crate::account::{Result, RobloxSession};
use crate::connections_api::{self as api, Action, PeoplePage, Person, Presence};
use crate::style::{self, BLUE, bold};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum Tab { #[default] Friends, Requests, Search }

enum Event {
    Page(Tab, u64, bool, Result<PeoplePage>, Result<HashMap<u64, u8>>),
    Presence(Result<Vec<Presence>>),
    Count(Result<u64>),
    Images(Vec<(u64, egui::ColorImage)>),
    Act(u64, Action, Result<()>),
}

pub(crate) struct Connections {
    pub profile_request: Option<u64>,
    session: Option<Arc<RobloxSession>>,
    generation: u64,
    search_revision: u64,
    tx: mpsc::Sender<(u64, Event)>,
    rx: mpsc::Receiver<(u64, Event)>,
    friends: Vec<Person>,
    requests: Vec<Person>,
    results: Vec<Person>,
    cursors: HashMap<Tab, Option<String>>,
    loading: HashSet<Tab>,
    presence: HashMap<u64, Presence>,
    statuses: HashMap<u64, u8>,
    textures: HashMap<u64, egui::TextureHandle>,
    asked: HashSet<u64>,
    presence_loading: bool,
    next_presence: Instant,
    count: Option<u64>,
    tab: Tab,
    query: String,
    submitted_query: String,
    writing: bool,
    confirm: Option<Person>,
    error: Option<String>,
    offline: bool,
}

impl Connections {
    pub fn new(offline: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        Self { profile_request: None, session: None, generation: 0, search_revision: 0, tx, rx,
            friends: Vec::new(), requests: Vec::new(), results: Vec::new(), cursors: HashMap::new(),
            loading: HashSet::new(), presence: HashMap::new(), statuses: HashMap::new(),
            textures: HashMap::new(), asked: HashSet::new(), presence_loading: false,
            next_presence: Instant::now(), count: None, tab: Tab::Friends, query: String::new(),
            submitted_query: String::new(), writing: false, confirm: None, error: None, offline }
    }

    pub fn sync_session(&mut self, ctx: &egui::Context, session: Option<Arc<RobloxSession>>) {
        if matches!((&self.session, &session), (Some(a), Some(b)) if Arc::ptr_eq(a, b))
            || (self.session.is_none() && session.is_none()) { return }
        let generation = self.generation + 1;
        *self = Self::new(self.offline);
        self.generation = generation;
        self.session = session;
        self.refresh(ctx);
    }

    pub fn close_dialog(&mut self) { self.confirm = None; }
    pub fn busy(&self) -> bool { !self.loading.is_empty() || self.writing }

    fn refresh(&mut self, ctx: &egui::Context) {
        let Some(session) = self.session.clone() else { return };
        if self.offline || self.writing { return }
        self.generation += 1;
        self.loading.clear();
        self.asked.clear();
        self.presence.clear();
        self.presence_loading = false;
        self.error = None;
        if !self.submitted_query.is_empty() { self.search_revision += 1; self.load(ctx, Tab::Search, false); }
        self.load(ctx, Tab::Friends, false);
        self.load(ctx, Tab::Requests, false);
        let (tx, generation, ctx) = (self.tx.clone(), self.generation, ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send((generation, Event::Count(api::count(&session))));
            ctx.request_repaint();
        });
    }

    fn load(&mut self, ctx: &egui::Context, tab: Tab, more: bool) {
        let Some(session) = self.session.clone() else { return };
        if self.offline || self.loading.contains(&tab) { return }
        let cursor = match more { true => self.cursors.get(&tab).cloned().flatten(), false => None };
        if more && cursor.is_none() { return }
        self.loading.insert(tab);
        let (tx, generation, revision, query, ctx) = (self.tx.clone(), self.generation, self.search_revision, self.submitted_query.clone(), ctx.clone());
        std::thread::spawn(move || {
            let page = match tab {
                Tab::Friends => api::friends(&session, cursor.as_deref()),
                Tab::Requests => api::requests(&session, cursor.as_deref()),
                Tab::Search => api::search(&session, &query, cursor.as_deref()),
            };
            let statuses = match (&page, tab) {
                (Ok(page), Tab::Search) => api::statuses(&session, &page.data),
                _ => Ok(HashMap::new()),
            };
            let _ = tx.send((generation, Event::Page(tab, revision, more, page, statuses)));
            ctx.request_repaint();
        });
    }

    fn request_presence(&mut self, ctx: &egui::Context) {
        let Some(session) = self.session.clone() else { return };
        if self.offline || self.presence_loading || self.friends.is_empty() { return }
        self.presence_loading = true;
        self.next_presence = Instant::now() + Duration::from_secs(60);
        let (ids, tx, generation, ctx) = (self.friends.iter().map(|p| p.id).collect::<Vec<_>>(), self.tx.clone(), self.generation, ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send((generation, Event::Presence(api::presence(&session, &ids))));
            ctx.request_repaint();
        });
    }

    fn act(&mut self, ctx: &egui::Context, id: u64, action: Action) {
        let Some(session) = self.session.clone() else { return };
        if self.offline || self.writing { return }
        self.writing = true;
        self.error = None;
        let (tx, generation, ctx) = (self.tx.clone(), self.generation, ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send((generation, Event::Act(id, action, api::act(&session, id, action, api::FriendshipOrigin::PlayerSearch))));
            ctx.request_repaint();
        });
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((generation, event)) = self.rx.try_recv() {
            if generation != self.generation { continue }
            match event {
                Event::Page(tab, revision, more, result, statuses) => {
                    if tab == Tab::Search && revision != self.search_revision { continue }
                    self.loading.remove(&tab);
                    match result {
                        Ok(page) => {
                            let ids = page.data.iter().filter_map(|p| self.asked.insert(p.id).then_some(p.id)).collect::<Vec<_>>();
                            self.cursors.insert(tab, page.next_page_cursor.filter(|c| !c.is_empty()));
                            let rows = match tab { Tab::Friends => &mut self.friends, Tab::Requests => &mut self.requests, Tab::Search => &mut self.results };
                            if !more { rows.clear(); }
                            for p in page.data { if !rows.iter().any(|old| old.id == p.id) { rows.push(p); } }
                            if !self.offline && !ids.is_empty() {
                                let (tx, ctx) = (self.tx.clone(), ctx.clone());
                                std::thread::spawn(move || { let _ = tx.send((generation, Event::Images(api::headshots(&ids, 150)))); ctx.request_repaint(); });
                            }
                            if tab == Tab::Friends { self.request_presence(ctx); }
                        }
                        Err(error) => self.error = Some(error),
                    }
                    match statuses { Ok(statuses) => self.statuses.extend(statuses), Err(error) => self.error = Some(error) }
                }
                Event::Presence(result) => {
                    self.presence_loading = false;
                    match result {
                        Ok(rows) => { self.presence = rows.into_iter().map(|p| (p.user_id, p)).collect(); }
                        Err(error) => { self.presence.clear(); self.error = Some(error); }
                    }
                }
                Event::Count(result) => match result { Ok(n) => self.count = Some(n), Err(error) => self.error = Some(error) },
                Event::Images(images) => for (id, image) in images { self.textures.insert(id, ctx.load_texture(format!("connection-{id}"), image, egui::TextureOptions::LINEAR)); },
                Event::Act(id, action, result) => {
                    self.writing = false;
                    match result {
                        Ok(()) => {
                            self.statuses.insert(id, match action { Action::Request => 2, Action::Accept => 1, _ => 0 });
                            if matches!(action, Action::Accept | Action::Ignore) { self.requests.retain(|p| p.id != id); }
                            if action == Action::Remove { self.friends.retain(|p| p.id != id); }
                            self.count = None;
                            self.refresh(ctx);
                        }
                        Err(error) => self.error = Some(error),
                    }
                }
            }
        }
        if self.session.is_some() && !self.offline {
            if Instant::now() >= self.next_presence { self.request_presence(ctx); }
            ctx.request_repaint_after(Duration::from_secs(60));
        }
    }

    fn avatar(&self, ui: &mut egui::Ui, person: &Person, size: f32) -> egui::Response {
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::click());
        ui.painter().circle_filled(rect.center(), size * 0.5, style::colors(ui.ctx()).hover);
        if let Some(texture) = self.textures.get(&person.id) {
            egui::Image::new(texture).corner_radius((size * 0.5) as u8).paint_at(ui, rect);
        }
        if !self.textures.contains_key(&person.id) { style::icon(ui.painter(), rect.shrink(size * 0.24), "avatar", style::colors(ui.ctx()).muted); }
        if let Some(presence) = self.presence.get(&person.id) && (1..=3).contains(&presence.user_presence_type) {
            let color = match presence.user_presence_type { 2 => BLUE, _ => Color32::from_rgb(82, 207, 121) };
            ui.painter().circle_filled(rect.right_bottom() - Vec2::splat(size * 0.13), size * 0.09, color);
        }
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    }

    pub fn carousel(&mut self, ui: &mut egui::Ui) -> bool {
        let mut open = false;
        let mut profile = None;
        ui.horizontal(|ui| {
            ui.label(bold("Connections", 22.0));
            if let Some(count) = self.count { ui.label(RichText::new(count.to_string()).color(style::colors(ui.ctx()).muted)); }
            if self.loading.contains(&Tab::Friends) { ui.spinner(); }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { if ui.button("See All").clicked() { open = true; } });
        });
        egui::ScrollArea::horizontal().id_salt("real-connections").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.allocate_ui(Vec2::new(88.0, 110.0), |ui| {
                    if ui.add_sized([70.0, 70.0], egui::Button::new(RichText::new("+").size(34.0)).corner_radius(35)).clicked() { open = true; }
                    ui.label("Connect");
                });
                let mut people: Vec<_> = self.friends.iter().collect();
                people.sort_by_key(|p| (std::cmp::Reverse(self.presence.get(&p.id).map(|p| p.user_presence_type).unwrap_or(0)), p.display_name.to_lowercase()));
                for p in people.into_iter().take(30) {
                    ui.allocate_ui_with_layout(Vec2::new(88.0, 110.0), egui::Layout::top_down(egui::Align::Center), |ui| {
                        if self.avatar(ui, p, 70.0).on_hover_text(self.presence.get(&p.id).map(Presence::label).unwrap_or("")).clicked() { profile = Some(p.id); }
                        ui.add(egui::Label::new(&p.display_name).truncate());
                    });
                }
            });
        });
        self.profile_request = profile;
        open
    }

    pub fn show(&mut self, ui: &mut egui::Ui) -> bool {
        let ctx = ui.ctx().clone();
        let mut login = false;
        ui.horizontal(|ui| {
            ui.label(bold("Connections", 32.0));
            if let Some(count) = self.count { ui.label(RichText::new(count.to_string()).size(24.0).color(style::colors(ui.ctx()).muted)); }
            if self.busy() { ui.spinner(); }
        });
        if self.session.is_none() {
            if ui.button("Log In").clicked() { login = true; }
            return login;
        }
        ui.horizontal_wrapped(|ui| {
            for (tab, name) in [(Tab::Friends, "Connections"), (Tab::Requests, "Requests"), (Tab::Search, "Find people")] {
                if ui.selectable_label(self.tab == tab, name).clicked() { self.tab = tab; }
            }
            if ui.add_enabled(!self.writing && !self.offline, egui::Button::new("Refresh")).clicked() { self.refresh(&ctx); }
        });
        ui.separator();
        if self.tab == Tab::Search {
            ui.horizontal_wrapped(|ui| {
                let input = ui.add(egui::TextEdit::singleline(&mut self.query).hint_text("Search people (3+ characters)"));
                let submit = input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let button = ui.add_enabled(self.query.trim().chars().count() >= 3 && !self.offline, egui::Button::new("Search")).clicked();
                if (button || submit) && self.query.trim().chars().count() >= 3 && !self.offline {
                    self.search_revision += 1;
                    self.submitted_query = self.query.trim().into();
                    self.results.clear();
                    self.statuses.clear();
                    self.loading.remove(&Tab::Search);
                    self.load(&ctx, Tab::Search, false);
                }
            });
        }
        if let Some(error) = &self.error { ui.label(RichText::new(error).color(Color32::from_rgb(255, 174, 150))); }
        let rows = match self.tab { Tab::Friends => self.friends.clone(), Tab::Requests => self.requests.clone(), Tab::Search => self.results.clone() };
        if rows.is_empty() && !self.loading.contains(&self.tab) {
            let caption = match self.tab { Tab::Friends => "No connections yet", Tab::Requests => "No connection requests", Tab::Search => "Find people to connect with" };
            ui.label(RichText::new(caption).color(style::colors(ui.ctx()).muted));
        }
        for person in rows {
            egui::Frame::new().fill(style::colors(ui.ctx()).surface).corner_radius(10).inner_margin(12).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    if self.avatar(ui, &person, 64.0).clicked() { self.profile_request = Some(person.id); }
                    ui.vertical(|ui| {
                        ui.label(bold(&person.display_name, 18.0));
                        ui.label(RichText::new(format!("@{}", person.name)).color(style::colors(ui.ctx()).muted));
                        if let Some(p) = self.presence.get(&person.id) { ui.label(RichText::new(p.label()).size(13.0).color(style::colors(ui.ctx()).muted)); }
                    });
                    ui.add_enabled_ui(!self.writing && !self.offline, |ui| {
                        let status = match self.tab { Tab::Friends => Some(1), Tab::Requests => Some(3), Tab::Search => self.statuses.get(&person.id).copied() };
                        match status {
                            Some(1) => { if ui.button("Remove").clicked() { self.confirm = Some(person.clone()); } }
                            Some(2) => { ui.label(RichText::new("Request sent").color(style::colors(ui.ctx()).muted)); }
                            Some(3) => {
                                if ui.add(egui::Button::new(RichText::new("Accept").color(style::TEXT)).fill(BLUE)).clicked() { self.act(&ctx, person.id, Action::Accept); }
                                if ui.button("Ignore").clicked() { self.act(&ctx, person.id, Action::Ignore); }
                            }
                            Some(0) if self.session.as_ref().is_some_and(|s| s.profile.id != person.id) => {
                                let connect = ui.add(egui::Button::new(RichText::new("Connect").color(style::TEXT)).fill(BLUE));
                                if connect.clicked() { self.act(&ctx, person.id, Action::Request); }
                            }
                            _ => {}
                        }
                    });
                    if ui.button("Profile").clicked() { self.profile_request = Some(person.id); }
                });
            });
        }
        if self.loading.contains(&self.tab) { ui.spinner(); }
        if self.cursors.get(&self.tab).and_then(|c| c.as_ref()).is_some()
            && ui.add_enabled(!self.loading.contains(&self.tab) && !self.offline, egui::Button::new("Load more")).clicked() {
            self.load(&ctx, self.tab, true);
        }
        if let Some(person) = self.confirm.clone() {
            let modal = egui::Modal::new(egui::Id::new("remove-connection")).show(&ctx, |ui| {
                ui.label(bold(format!("Remove {}?", person.display_name), 22.0));
                ui.horizontal(|ui| {
                    if ui.button("Remove connection").clicked() { self.confirm = None; self.act(&ctx, person.id, Action::Remove); }
                    if ui.button("Cancel").clicked() { self.confirm = None; }
                });
            });
            if modal.should_close() { self.confirm = None; }
        }
        login
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn connection_portraits_request_an_internal_profile_without_opening_a_browser() {
        let ctx = egui::Context::default();
        style::install(&ctx);
        let mut connections = Connections::new(true);
        connections.friends.push(Person { id: 1, name: "Roblox".into(), display_name: "Roblox".into() });
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(700.0, 500.0))),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input(), |ui| { connections.carousel(ui); });
        let position = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Circle(circle) if circle.radius == 35.0 => Some(circle.center),
            _ => None,
        }).unwrap();
        output.textures_delta.clear();
        for pressed in [true, false] {
            let mut input = input();
            input.events = vec![egui::Event::PointerMoved(position), egui::Event::PointerButton {
                pos: position, button: egui::PointerButton::Primary, pressed, modifiers: Default::default(),
            }];
            let mut output = ctx.run_ui(input, |ui| { connections.carousel(ui); });
            assert!(output.platform_output.commands.iter().all(|command| !matches!(command, egui::OutputCommand::OpenUrl(_))));
            output.textures_delta.clear();
        }
        assert_eq!(connections.profile_request, Some(1));
    }

    #[test]
    fn stale_pages_and_search_results_never_replace_current_connections() {
        let ctx = egui::Context::default();
        let mut c = Connections::new(true);
        c.generation = 4;
        c.search_revision = 2;
        let page = || Ok(PeoplePage { data: vec![Person { id: 1, name: "old".into(), display_name: "Old".into() }], next_page_cursor: None });
        c.tx.send((3, Event::Page(Tab::Friends, 0, false, page(), Ok(HashMap::new())))).unwrap();
        c.tx.send((4, Event::Page(Tab::Search, 1, false, page(), Ok(HashMap::new())))).unwrap();
        c.poll(&ctx);
        assert!(c.friends.is_empty());
        assert!(c.results.is_empty());
        c.tx.send((4, Event::Page(Tab::Friends, 0, false, page(), Ok(HashMap::new())))).unwrap();
        c.poll(&ctx);
        assert_eq!(c.friends.len(), 1);
    }
}
