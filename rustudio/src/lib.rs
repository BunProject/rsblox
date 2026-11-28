#[cfg(target_os = "android")]
mod android;
mod account;
mod avatar_api;
mod avatar_ui;
mod catalog;
mod assets;
mod connections_api;
mod connections;
mod experience;
mod avatar_model;
mod avatar3d_gpu;
mod avatar3d;
mod style;
mod diagnostics;
mod more;
mod about;
mod menu_list;
mod settings;

use catalog::Experience;
use egui::{Align2, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};
use style::{BACKGROUND, HOVER, MUTED, TEXT, bold, icon};

#[derive(Default)]
pub struct LaunchOptions {
    pub offline: bool,
    pub screenshot: Option<PathBuf>,
    pub avatar: bool,
    pub avatar_user: Option<u64>,
    pub login: bool,
    pub experience: Option<u64>,
    #[cfg(target_os = "android")]
    pub android_app: Option<android_activity::AndroidApp>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Page {
    #[default]
    Home,
    Charts,
    All,
    Avatar,
    Connections,
    Experience,
    More,
    About,
    AppInformation,
    Settings,
    DevicePreferences,
}

#[derive(Clone, Debug, PartialEq)]
enum Dialog {
    Settings,
}

pub struct ClientApp {
    account: account::Account,
    avatar: avatar_ui::AvatarEditor,
    connections: connections::Connections,
    details: experience::Details,
    more: more::More,
    preferences: settings::Preferences,
    detail_return: Page,
    options: LaunchOptions,
    page: Page,
    search: String,
    category: String,
    home: catalog::Feed,
    charts: catalog::Feed,
    all_source: Page,
    collection: Option<String>,
    dialog: Option<Dialog>,
    started: Instant,
    screenshot_requested: bool,
    show_preview: bool,
    log_export: Option<Receiver<account::Result<String>>>,
    log_status: Option<String>,
}

impl ClientApp {
    pub fn from_creation_context(cc: &eframe::CreationContext<'_>, options: LaunchOptions) -> Self {
        let mut app = Self::new(&cc.egui_ctx, options);
        app.preferences = settings::Preferences::load(cc.storage);
        app.preferences.apply(&cc.egui_ctx);
        app
    }
    pub fn new(ctx: &egui::Context, options: LaunchOptions) -> Self {
        style::install(ctx);
        diagnostics::event("client", &format!("start offline={} platform={}/{}", options.offline, std::env::consts::OS, std::env::consts::ARCH));
        let mut account = account::Account::new(ctx, options.offline || options.avatar_user.is_some());
        account.open = options.login;
        let mut avatar = avatar_ui::AvatarEditor::new(options.offline);
        if let Some(user) = options.avatar_user { avatar.preview_user(ctx, user); }
        let home = catalog::Feed::new(options.offline);
        let charts = catalog::Feed::new(options.offline);
        let mut app = Self {
            account,
            avatar,
            connections: connections::Connections::new(options.offline),
            details: experience::Details::new(options.offline),
            more: more::More::new(options.offline),
            preferences: settings::Preferences::default(),
            detail_return: Page::Home,
            page: match options.avatar || options.avatar_user.is_some() { true => Page::Avatar, false => Page::Home },
            options,
            search: String::new(),
            category: "All".into(),
            home, charts, all_source: Page::Home, collection: None,
            dialog: None,
            started: Instant::now(),
            screenshot_requested: false,
            show_preview: true,
            log_export: None,
            log_status: None,
        };
        if let Some(id) = app.options.experience { app.open_experience(ctx, id); }
        if !app.options.offline {
            app.refresh(ctx);
        }
        app
    }

    fn refresh(&mut self, ctx: &egui::Context) {
        self.feed_mut().refresh(ctx);
    }

    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(export) = &self.log_export && let Ok(result) = export.try_recv() {
            self.log_status = Some(result.unwrap_or_else(|error| error));
            self.log_export = None;
        }
        self.home.poll(ctx);
        self.charts.poll(ctx);
    }

    fn open_experience(&mut self, ctx: &egui::Context, id: u64) {
        let game = self.home.games.iter().chain(&self.charts.games).find(|game| game.universe_id == id).cloned()
            .unwrap_or_else(|| Experience { universe_id: id, place_id: 0, name: "Loading…".into(), creator: String::new(),
                description: String::new(), playing: None, rating: None, genre: String::new() });
        self.detail_return = self.page;
        self.page = Page::Experience;
        self.dialog = None;
        self.details.open(ctx, game);
    }

    fn go(&mut self, page: Page) {
        self.page = page;
        if page == Page::Home || page == Page::Charts { self.all_source = page; }
        self.search.clear();
        self.category = "All".into();
        self.collection = None;
        self.dialog = None;
    }

    fn feed(&self) -> &catalog::Feed {
        if self.page == Page::Charts || (self.page == Page::All && self.all_source == Page::Charts) { return &self.charts }
        &self.home
    }
    fn feed_mut(&mut self) -> &mut catalog::Feed {
        if self.page == Page::Charts || (self.page == Page::All && self.all_source == Page::Charts) { return &mut self.charts }
        &mut self.home
    }

    pub fn render(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if self.options.screenshot.is_some() {
            ctx.input_mut(|input| input.pointer = Default::default());
        }
        self.account.poll(&ctx);
        self.home.sync_session(&ctx, self.account.session.clone());
        self.poll(&ctx);
        self.avatar.sync_session(&ctx, self.account.session.clone());
        self.avatar.poll(&ctx);
        self.connections.sync_session(&ctx, self.account.session.clone());
        self.connections.poll(&ctx);
        self.details.sync_session(&ctx, self.account.session.clone());
        self.details.poll(&ctx);
        self.more.sync_session(self.account.session.clone());
        self.more.poll();
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            if self.dialog.is_none() && !self.account.open {
                match self.page {
                    Page::Experience => self.page = self.detail_return,
                    Page::About => self.go(Page::More),
                    Page::AppInformation => self.go(Page::About),
                    Page::Settings => self.go(Page::More),
                    Page::DevicePreferences => self.go(Page::Settings),
                    _ => {},
                }
            }
            self.dialog = None;
            self.account.close();
            self.avatar.close_dialog();
            self.connections.close_dialog();
            self.search.clear();
        }
        self.navigation(ui);
        self.top_bar(ui);
        if self.page == Page::Avatar && !self.search.trim().is_empty() { self.page = Page::All; }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BACKGROUND).inner_margin(match self.page { Page::More | Page::About | Page::AppInformation | Page::Settings | Page::DevicePreferences => egui::Margin::ZERO, _ => egui::Margin::symmetric(32, 22) }))
            .show(ui, |ui| {
                egui::ScrollArea::vertical().id_salt(("page", self.page as u8, self.search.is_empty(), self.details.game.as_ref().map(|game| game.universe_id), self.collection.as_deref()))
                    .auto_shrink([false, false]).show(ui, |ui| self.content(ui));
            });
        self.home.fetch_images(&ctx);
        self.charts.fetch_images(&ctx);
        self.show_dialog(&ctx);
        self.account.show(&ctx, self.options.offline);
    }

    fn navigation(&mut self, ui: &mut egui::Ui) {
        egui::Panel::left("navigation").exact_size(64.0).resizable(false).show_separator_line(false)
            .frame(egui::Frame::new().fill(BACKGROUND).inner_margin(egui::Margin::same(6)))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 48.0), Sense::click());
                style::logo(ui.painter(), rect.center(), 27.0, BACKGROUND);
                if response.on_hover_text("rsblox Home").clicked() {
                    self.go(Page::Home);
                }
                ui.add_space(16.0);
                for (name, glyph, active) in [
                    ("Home", "home", self.page == Page::Home),
                    ("Charts", "charts", self.page == Page::Charts || self.page == Page::All),
                    ("Avatar", "avatar", self.page == Page::Avatar),
                    ("Party", "party", false),
                    ("More", "more", matches!(self.page, Page::More | Page::About | Page::AppInformation | Page::Settings | Page::DevicePreferences)),
                ] {
                    ui.add_enabled_ui(name != "Party", |ui| {
                        // NavigationTab stacked: icon 28, line 14, gap 4, top/bottom padding 8.
                        let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 62.0), Sense::click());
                        let state = match (response.is_pointer_button_down_on(), response.hovered() || response.has_focus()) {
                            (true, _) => style::STATE_PRESS,
                            (false, true) => style::STATE_HOVER,
                            _ => egui::Color32::TRANSPARENT,
                        };
                        ui.painter().rect_filled(rect, 8, state);
                        let color = match active { true => TEXT, false => style::CONTENT };
                        style::icon_variant(ui.painter(), Rect::from_center_size(rect.center_top() + Vec2::new(0.0, 22.0), Vec2::splat(28.0)), glyph, color, active);
                        ui.painter().text(rect.center_bottom() - Vec2::new(0.0, 15.0), Align2::CENTER_CENTER, name, FontId::new(13.0, egui::FontFamily::Name("medium".into())), color);
                        if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            match name {
                                "Home" => self.go(Page::Home),
                                "Charts" => self.go(Page::Charts),
                                "Avatar" => self.go(Page::Avatar),
                                _ => self.go(Page::More),
                            }
                        }
                    });
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                    ui.label(RichText::new("rsblox").size(11.0).color(MUTED));
                    if style::icon_button(ui, "settings", "Settings").clicked() {
                        self.dialog = Some(Dialog::Settings);
                    }
                });
            });
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("top-bar").exact_size(64.0).resizable(false).show_separator_line(false)
            .frame(egui::Frame::new().fill(BACKGROUND).inner_margin(egui::Margin::symmetric(32, 12)))
            .show(ui, |ui| {
                if matches!(self.page, Page::About | Page::AppInformation | Page::Settings | Page::DevicePreferences) {
                    if about::header(ui, matches!(self.page, Page::About | Page::Settings)) {
                        self.go(match self.page { Page::AppInformation => Page::About, Page::DevicePreferences => Page::Settings, _ => Page::More });
                    }
                    return;
                }
                ui.horizontal_centered(|ui| {
                    let narrow = ui.available_width() < 700.0;
                    let label = self.account.session.as_ref()
                        .map(|session| session.profile.name.chars().take(match narrow { true => 8, false => 16 }).collect::<String>())
                        .unwrap_or_else(|| "Log In".into());
                    let account_width = ui.painter().layout_no_wrap(label.clone(), FontId::new(14.0, egui::FontFamily::Name("bold".into())), TEXT).size().x + 28.0;
                    let reserved = account_width.max(84.0) + match narrow { true => 16.0, false => 166.0 };
                    let width = (ui.available_width() - reserved).clamp(170.0, 720.0);
                    egui::Frame::new().fill(HOVER).corner_radius(8).inner_margin(egui::Margin::symmetric(12, 6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (rect, _) = ui.allocate_exact_size(Vec2::splat(21.0), Sense::hover());
                                icon(ui.painter(), rect, "search", MUTED);
                                let response = ui.add_sized([width - 59.0, 24.0], egui::TextEdit::singleline(&mut self.search)
                                    .id(egui::Id::new("experience-search")).hint_text("Search experiences")
                                    .font(FontId::proportional(16.0)).frame(egui::Frame::NONE));
                                if ui.input_mut(|input| input.consume_key(egui::Modifiers::CTRL, egui::Key::K)) {
                                    response.request_focus();
                                }
                            });
                        });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(egui::Button::new(bold(label, 14.0).color(BACKGROUND)).fill(TEXT).min_size(Vec2::new(84.0, 36.0))).clicked() {
                            self.dialog = None;
                            self.account.open = true;
                        }
                        if !narrow {
                            if style::icon_button(ui, "settings", "Settings").clicked() {
                                self.dialog = Some(Dialog::Settings);
                            }
                            ui.add_enabled_ui(false, |ui| style::icon_button(ui, "robux", "Robux"));
                            ui.add_enabled_ui(false, |ui| style::icon_button(ui, "bell", "Notifications"));
                        }
                    });
                });
            });
    }

    fn content(&mut self, ui: &mut egui::Ui) {
        if self.page == Page::More {
            match self.more.show(ui) {
                Some(more::Item::Friends) => self.go(Page::Connections),
                Some(more::Item::Settings) => self.go(Page::Settings),
                Some(more::Item::About) => self.go(Page::About),
                Some(more::Item::Terms) => ui.ctx().open_url(egui::OpenUrl::new_tab("https://www.roblox.com/info/terms")),
                Some(more::Item::LogOut) => self.account.sign_out(ui.ctx()),
                _ => {},
            }
            return;
        }
        if self.page == Page::Settings {
            let Some(menu) = self.more.settings_menu() else {
                ui.add_space(40.0);
                if !self.more.show_status(ui, 60.0) { ui.label("Unavailable."); }
                return;
            };
            if menu.show(ui) { self.go(Page::DevicePreferences); }
            return;
        }
        if self.page == Page::DevicePreferences {
            self.preferences.show(ui);
            return;
        }
        if self.page == Page::AppInformation {
            about::information(ui);
            return;
        }
        if self.page == Page::About {
            if !self.more.about_available() {
                ui.add_space(40.0);
                if !self.more.show_status(ui, 60.0) { ui.label("Unavailable."); }
                return;
            }
            if about::show(ui) { self.go(Page::AppInformation); }
            return;
        }
        if self.page == Page::Experience {
            if let Some(game) = &mut self.details.game
                && let Some(source) = self.home.games.iter().chain(&self.charts.games).find(|source| source.universe_id == game.universe_id) { game.rating = source.rating; }
            let icon = self.details.game.as_ref().and_then(|game| self.home.textures.get(&game.universe_id).or_else(|| self.charts.textures.get(&game.universe_id)));
            let (back, login) = self.details.show(ui, icon);
            if back { self.page = self.detail_return; }
            if login { self.account.open = true; }
            return;
        }
        if self.page == Page::Connections {
            if self.connections.show(ui) { self.account.open = true; }
            return;
        }
        if self.page == Page::Avatar {
            if self.avatar.show(ui) { self.account.open = true; }
            return;
        }
        self.feed_mut().ensure_loaded(ui.ctx());
        let searching = !self.search.trim().is_empty();
        let title = match searching {
            true => "Search",
            false => match self.page {
                Page::Home => "Home", Page::Charts => "Charts",
                Page::All => self.collection.as_ref().and_then(|id| self.feed().collections.iter().find(|collection| collection.id == *id)).map(|collection| collection.title.as_str()).unwrap_or("Experiences"),
                Page::Avatar => "Avatar", Page::Connections => "Connections", Page::Experience => "Experience", Page::More => "More", Page::About => "About", Page::AppInformation => "App Information", Page::Settings => "Settings", Page::DevicePreferences => "Device Preferences",
            },
        };
        let (heading, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::hover());
        ui.painter().text(heading.left_center(), Align2::LEFT_CENTER, title,
            FontId::new(32.0, egui::FontFamily::Name("bold".into())), TEXT);
        let status = match (self.options.offline, self.feed().loading, self.feed().errors.is_empty()) {
            (true, _, _) => "Offline",
            (_, true, _) => "Loading…",
            (_, _, false) => "Some data unavailable",
            _ => "",
        };
        if heading.width() > 520.0 {
            let status_rect = ui.painter().text(heading.right_center() - Vec2::new(8.0, 0.0),
                Align2::RIGHT_CENTER, status, FontId::proportional(12.0), MUTED);
            if !self.feed().errors.is_empty() {
                ui.interact(status_rect, egui::Id::new("network-status"), Sense::hover())
                    .on_hover_text(self.feed().errors.join("\n"));
            }
        }
        ui.add_space(18.0);
        if searching || self.page == Page::All {
            self.catalog_page(ui, searching);
            return;
        }
        if self.page == Page::Home && self.show_preview {
            if self.connections.carousel(ui) { self.go(Page::Connections); }
            ui.add_space(25.0);
        }
        self.collection_rows(ui);
    }

    fn section_header(&mut self, ui: &mut egui::Ui, title: &str, see_all: bool) -> bool {
        let mut clicked = false;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::hover());
        ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, title,
            FontId::new(22.0, egui::FontFamily::Name("bold".into())), TEXT);
        if see_all {
            let button = Rect::from_min_max(rect.right_top() - Vec2::new(88.0, 0.0), rect.right_bottom() - Vec2::new(8.0, 0.0));
            let response = ui.interact(button, ui.id().with(("see-all", title)), Sense::click());
            if response.hovered() {
                ui.painter().rect_filled(button, 6, HOVER);
            }
            ui.painter().text(button.center(), Align2::CENTER_CENTER, "See All  ›", FontId::proportional(14.0), TEXT);
            clicked = response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
        }
        clicked
    }


    fn collection_rows(&mut self, ui: &mut egui::Ui) {
        let collections = self.feed().collections.clone();
        for collection in collections {
            if self.section_header(ui, &collection.title, true) {
                self.all_source = self.page;
                self.go(Page::All);
                self.collection = Some(collection.id);
                return;
            }
            let games = collection.games.iter().filter_map(|id| self.feed().games.iter().find(|game| game.universe_id == *id).cloned()).collect::<Vec<_>>();
            let mut opened = None;
            egui::ScrollArea::horizontal().id_salt(("collection", &collection.id, self.page as u8)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    for game in games {
                        let response = game_card(ui, &game, self.feed().textures.get(&game.universe_id), 170.0);
                        if ui.is_rect_visible(response.rect) { self.feed_mut().want_image(game.universe_id); }
                        if response.clicked() { opened = Some(game.universe_id); }
                    }
                });
            });
            if let Some(id) = opened { self.open_experience(ui.ctx(), id); return; }
            ui.add_space(22.0);
        }
        self.feed_controls(ui);
    }

    fn feed_controls(&mut self, ui: &mut egui::Ui) {
        if self.feed().loading { ui.horizontal(|ui| { ui.spinner(); ui.label("Loading experiences…"); }); }
        if !self.feed().loading && self.feed().collections.is_empty() {
            ui.label(match self.options.offline { true => "You're offline.", false => "No experiences available." });
        }
        if let Some(error) = self.feed().errors.first().cloned() {
            ui.label(RichText::new(error).color(MUTED));
            if ui.button("Retry").clicked() { self.refresh(ui.ctx()); }
        }
        if self.feed().next.is_some() && self.collection.is_none()
            && ui.add_enabled(!self.feed().loading, egui::Button::new("Load more")).clicked() {
            self.feed_mut().more(ui.ctx());
        }
    }

    fn catalog_page(&mut self, ui: &mut egui::Ui, searching: bool) {
        if searching {
            ui.label(RichText::new(format!("Results for “{}”", self.search.trim())).color(MUTED));
            ui.add_space(12.0);
        }
        let genres = self.feed().games.iter().map(|game| game.genre.clone()).filter(|genre| !genre.is_empty()).collect::<std::collections::BTreeSet<_>>();
        ui.horizontal_wrapped(|ui| {
            for genre in std::iter::once("All".to_string()).chain(genres) {
                if ui.add(egui::Button::new(&genre).selected(self.category == genre).corner_radius(20)).clicked() {
                    self.category = genre;
                }
            }
        });
        ui.add_space(18.0);
        let collection = self.collection.as_ref().and_then(|id| self.feed().collections.iter().find(|collection| collection.id == *id));
        if self.collection.is_some() && collection.is_none() && !self.feed().loading {
            ui.label("This collection is no longer available.");
            if ui.button("Back").clicked() { self.go(self.all_source); }
            return;
        }
        let candidates = match collection {
            Some(collection) => collection.games.iter().filter_map(|id| self.feed().games.iter().position(|game| game.universe_id == *id)).collect::<Vec<_>>(),
            None => (0..self.feed().games.len()).collect(),
        };
        let indices = candidates.into_iter().filter(|index| {
            let game = &self.feed().games[*index];
            game.matches(&self.search) && (self.category == "All" || game.genre == self.category)
        }).collect::<Vec<_>>();
        if indices.is_empty() {
            if self.feed().loading { self.feed_controls(ui); return; }
            ui.add_space(64.0);
            ui.vertical_centered(|ui| {
                ui.label(bold("No experiences found", 24.0));
                ui.label(RichText::new("Try another name, creator, or category.").color(MUTED));
                if ui.button("Clear search and filters").clicked() {
                    self.search.clear(); self.category = "All".into();
                }
            });
            self.feed_controls(ui);
            return;
        }
        self.game_grid(ui, &indices, "catalog");
        self.feed_controls(ui);
    }

    fn game_grid(&mut self, ui: &mut egui::Ui, indices: &[usize], id: &str) {
        let columns = ((ui.available_width() + 16.0) / 185.0).floor().max(1.0) as usize;
        let width = ((ui.available_width() - 16.0 * (columns - 1) as f32) / columns as f32).floor();
        let games = indices.iter().map(|index| self.feed().games[*index].clone()).collect::<Vec<_>>();
        let mut opened = None;
        egui::Grid::new(id).spacing(Vec2::new(16.0, 20.0)).show(ui, |ui| {
            for (slot, game) in games.iter().enumerate() {
                let response = game_card(ui, game, self.feed().textures.get(&game.universe_id), width);
                if ui.is_rect_visible(response.rect) { self.feed_mut().want_image(game.universe_id); }
                if response.clicked() { opened = Some(game.universe_id); }
                if (slot + 1) % columns == 0 { ui.end_row(); }
            }
        });
        if let Some(id) = opened { self.open_experience(ui.ctx(), id); }
    }

    fn show_dialog(&mut self, ctx: &egui::Context) {
        let Some(Dialog::Settings) = self.dialog else { return };
        let response = egui::Modal::new(egui::Id::new("client-dialog")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 80.0).clamp(240.0, 520.0));
            ui.label(bold("Settings", 24.0));
            ui.label(RichText::new(format!("rsblox {}", env!("CARGO_PKG_VERSION"))).color(MUTED));
            ui.separator();
            ui.checkbox(&mut self.show_preview, "Show Connections");
            let account = self.account.session.as_ref().map(|session| session.profile.display())
                .unwrap_or_else(|| "Not signed in".into());
            ui.label(RichText::new(account).color(MUTED));
            if ui.button("Manage account").clicked() {
                self.dialog = None;
                self.account.open = true;
            }
            if let Some(error) = &self.account.error {
                ui.label(RichText::new(error).size(13.0).color(MUTED));
            }
            if ui.add_enabled(!self.feed().loading && !self.options.offline, egui::Button::new("Refresh experiences")).clicked() {
                self.refresh(ctx);
            }
            if ui.add_enabled(self.log_export.is_none(), egui::Button::new("Export log")).clicked() {
                let (tx, rx) = mpsc::channel();
                self.log_export = Some(rx);
                self.log_status = None;
                let ctx = ctx.clone();
                #[cfg(target_os = "android")]
                let activity = self.options.android_app.clone();
                std::thread::spawn(move || {
                    let result = diagnostics::export(
                        #[cfg(target_os = "android")]
                        activity,
                    );
                    let _ = tx.send(result);
                    ctx.request_repaint();
                });
            }
            if let Some(status) = &self.log_status { ui.label(RichText::new(status).size(12.0).color(MUTED)); }
            if self.options.offline {
                ui.label(RichText::new("Offline mode: network requests are disabled.").color(MUTED));
            }
            for error in self.home.errors.iter().chain(&self.charts.errors) {
                ui.label(RichText::new(error).size(12.0).color(MUTED));
            }
            ui.add_space(12.0);
            if ui.button("Close").clicked() {
                self.dialog = None;
            }
        });
        if response.should_close() {
            self.dialog = None;
        }
    }

    fn capture(&mut self, ctx: &egui::Context) {
        let Some(path) = self.options.screenshot.as_ref() else { return };
        for event in ctx.input(|input| input.events.clone()) {
            if let egui::Event::Screenshot { image, .. } = event {
                let save = || -> Result<(), Box<dyn std::error::Error>> {
                    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
                        std::fs::create_dir_all(parent)?;
                    }
                    image::save_buffer(path, image.as_raw(), image.width() as u32, image.height() as u32, image::ColorType::Rgba8)?;
                    Ok(())
                };
                if let Err(error) = save() {
                    eprintln!("Screenshot failed: {error}");
                    std::process::exit(1);
                }
                println!("Saved {}", path.display());
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
        }
        let ready = self.started.elapsed() > Duration::from_millis(500)
            && (!(self.home.loading || self.charts.loading || self.home.pending_images > 0 || self.charts.pending_images > 0 || self.account.busy || self.connections.busy() || self.details.busy() || self.avatar.loading || self.avatar.viewer.loading || self.avatar.pending_images > 0) || self.started.elapsed() > Duration::from_secs(25));
        if ready && !self.screenshot_requested {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            self.screenshot_requested = true;
        }
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}

impl eframe::App for ClientApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        let touch = input.events.iter().any(|event| matches!(event, egui::Event::Touch { .. })) || ctx.input(|input| input.any_touches());
        ctx.options_mut(|options| options.input_options.max_click_duration = match touch {
            true => egui::InputOptions::default().max_click_duration,
            false => f64::INFINITY,
        });
    }
    fn save(&mut self, storage: &mut dyn eframe::Storage) { self.preferences.save(storage); }

    fn persist_egui_memory(&self) -> bool { false }
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if self.page == Page::Avatar && let Some(state) = frame.wgpu_render_state() { self.avatar.viewer.install_gpu(state); }
        self.render(ui);
        self.capture(ui.ctx());
    }
}

fn artwork(ui: &egui::Ui, rect: Rect, texture: Option<&egui::TextureHandle>) {
    if let Some(texture) = texture {
        egui::Image::new(texture).corner_radius(9).paint_at(ui, rect);
        return;
    }
    ui.painter().rect_filled(rect, 9, HOVER);
    style::logo(ui.painter(), rect.center(), rect.width() * 0.2, HOVER);
    ui.painter().text(rect.center_bottom() - Vec2::new(0.0, 17.0), Align2::CENTER_CENTER,
        "Image unavailable", FontId::proportional(11.0), MUTED);
}

fn game_card(ui: &mut egui::Ui, game: &Experience, texture: Option<&egui::TextureHandle>, width: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, width + 76.0), Sense::click());
    let cover = Rect::from_min_size(rect.min, Vec2::splat(width));
    artwork(ui, cover, texture);
    if response.hovered() {
        ui.painter().rect_stroke(cover.expand(2.0), 10, Stroke::new(2.0, MUTED), egui::StrokeKind::Outside);
    }
    let painter = ui.painter().with_clip_rect(rect);
    let font = FontId::new(16.0, egui::FontFamily::Name("bold".into()));
    let mut job = egui::text::LayoutJob::simple(game.name.clone(), font, TEXT, width);
    job.wrap.max_rows = 2;
    job.wrap.break_anywhere = false;
    let galley = painter.layout_job(job);
    painter.galley(cover.left_bottom() + Vec2::new(0.0, 9.0), galley, TEXT);
    let baseline = rect.bottom() - 12.0;
    icon(&painter, Rect::from_center_size(Pos2::new(rect.left() + 7.0, baseline), Vec2::splat(14.0)), "like", MUTED);
    let rating = game.rating.map(|rating| format!("{rating}%")).unwrap_or_else(|| "—".into());
    painter.text(Pos2::new(rect.left() + 19.0, baseline), Align2::LEFT_CENTER, rating, FontId::proportional(13.0), MUTED);
    icon(&painter, Rect::from_center_size(Pos2::new(rect.left() + 76.0, baseline), Vec2::splat(14.0)), "avatar", MUTED);
    let playing = game.playing.map(catalog::compact).unwrap_or_else(|| "—".into());
    painter.text(Pos2::new(rect.left() + 89.0, baseline), Align2::LEFT_CENTER, playing, FontId::proportional(13.0), MUTED);
    let caption = match game.creator.is_empty() { true => game.name.clone(), false => format!("{}\nBy {}", game.name, game.creator) };
    response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(caption)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offline_app(ctx: &egui::Context) -> ClientApp {
        let mut app = ClientApp::new(ctx, LaunchOptions { offline: true, ..Default::default() });
        app.home.games = catalog::test_experiences();
        let ids = app.home.games.iter().map(|game| game.universe_id).collect::<Vec<_>>();
        app.home.collections = vec![
            catalog::Collection { id: "continue".into(), title: "Continue".into(), games: ids[..6].to_vec() },
            catalog::Collection { id: "recommended".into(), title: "Recommended For You".into(), games: ids },
        ];
        app.charts.games = app.home.games.clone();
        app.charts.collections = app.home.collections.clone();
        app
    }
    fn frame(app: &mut ClientApp, ctx: &egui::Context, width: f32) -> egui::FullOutput {
        let mut output = ctx.run_ui(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 1000.0))),
            ..Default::default()
        }, |ui| app.render(ui));
        output.textures_delta.clear();
        output
    }

    fn texts(output: &egui::FullOutput) -> String {
        output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_string()),
            _ => None,
        }).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn startup_does_not_invent_home_collections_and_see_all_keeps_server_order() {
        let ctx = egui::Context::default();
        let mut empty = ClientApp::new(&ctx, LaunchOptions { offline: true, ..Default::default() });
        let output = frame(&mut empty, &ctx, 1440.0);
        assert!(!texts(&output).contains("Continue"));
        assert!(empty.home.games.is_empty() && empty.home.collections.is_empty());
        let mut app = offline_app(&ctx);
        app.home.collections = vec![catalog::Collection { id:"ordered".into(), title:"Roblox collection".into(), games:vec![6035872082,994732206] }];
        app.go(Page::All); app.collection = Some("ordered".into());
        frame(&mut app, &ctx, 1440.0);
        let output = frame(&mut app, &ctx, 1440.0);
        let text = texts(&output);
        assert!(text.contains("Roblox collection"));
        assert!(text.find("RIVALS").unwrap() < text.find("Blox Fruits").unwrap());
        assert!(!text.contains("Brookhaven RP"));
    }
    #[test]
    fn navigation_uses_original_desktop_type_colors_and_selected_state() {
        let ctx = egui::Context::default();
        let mut app = offline_app(&ctx);
        frame(&mut app, &ctx, 1440.0);
        click_text(&mut app, &ctx, "Charts");
        let output = frame(&mut app, &ctx, 1440.0);
        for label in ["Home", "Charts", "Avatar", "Party", "More"] {
            let text = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.pos.x < 64.0 && text.galley.text() == label => Some(text),
                _ => None,
            }).unwrap();
            assert!((text.pos.x + text.galley.size().x / 2.0 - 32.0).abs() < 0.1, "{label}: position={:?}, size={:?}", text.pos, text.galley.size());
            let format = &text.galley.job.sections[0].format;
            assert_eq!(format.font_id, FontId::new(13.0, egui::FontFamily::Name("medium".into())));
            assert_eq!(format.color, match label { "Charts" => TEXT, _ => style::CONTENT });
            assert!(text.pos.x >= 6.0 && text.pos.x + text.galley.size().x <= 58.0);
        }
        assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if text.pos.x < 64.0 && text.galley.text() == "Connections")));
        assert_eq!(app.page, Page::Charts);
        click_text(&mut app, &ctx, "Party");
        assert_eq!(app.page, Page::Charts);
        assert!(app.dialog.is_none());
    }
    #[test]
    fn more_is_a_page_and_policy_tiles_drive_real_navigation_without_fake_routes() {
        let ctx = egui::Context::default();
        let mut app = offline_app(&ctx);
        frame(&mut app, &ctx, 1440.0);
        click_text(&mut app, &ctx, "More");
        assert_eq!(app.page, Page::More);
        assert!(app.dialog.is_none());
        let output = frame(&mut app, &ctx, 1440.0);
        assert!(texts(&output).contains("Terms"));
        assert!(!texts(&output).contains("Marketplace"));
        app.more.use_reference_policy();
        let output = frame(&mut app, &ctx, 1440.0);
        let text = texts(&output);
        for label in ["Marketplace", "Profile", "Connections", "Communities", "Inventory", "Settings", "Quick Login"] {
            assert!(text.contains(label), "Missing policy tile: {label}");
        }
        let cards = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Rect(rect) if rect.fill.a() != 0 && (rect.rect.width() - 165.0).abs() < 0.1 && (rect.rect.height() - 165.0).abs() < 0.1 => Some(rect.rect),
            _ => None,
        }).collect::<Vec<_>>();
        assert_eq!(cards.len(), 13);
        assert!((cards[0].left() - 291.5).abs() < 0.1, "{:?}", cards[0]);
        assert!((cards[1].left() - cards[0].right() - 24.0).abs() < 0.1);
        click_text(&mut app, &ctx, "Marketplace");
        assert_eq!(app.page, Page::More);
        assert!(app.dialog.is_none());
        click_text(&mut app, &ctx, "Connections");
        assert_eq!(app.page, Page::Connections);
        click_text(&mut app, &ctx, "More");
        click_text(&mut app, &ctx, "Settings");
        assert_eq!(app.page, Page::Settings);
        assert!(app.dialog.is_none());
    }

    #[test]
    fn settings_root_uses_original_list_and_device_preferences_changes_real_motion_state() {
        for page in [Page::Settings, Page::About] {
            let ctx = egui::Context::default();
            let mut app = offline_app(&ctx);
            app.go(page);
            let output = frame(&mut app, &ctx, 1440.0);
            assert!(texts(&output).contains("Offline"));
            assert!(!texts(&output).contains("Unavailable."));
        }
        for (width, left, row_width) in [(1440.0, 240.0, 1024.0), (800.0, 124.0, 616.0)] {
            let ctx = egui::Context::default();
            let mut app = offline_app(&ctx);
            app.more.use_reference_policy();
            app.go(Page::Settings);
            frame(&mut app, &ctx, width);
            let output = frame(&mut app, &ctx, width);
            let labels = output.shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if ["Account Info", "Security", "Privacy & content maturity", "Spending", "Subscriptions", "Notifications", "Device Preferences"].contains(&text.galley.text()) => Some(text),
                _ => None,
            }).collect::<Vec<_>>();
            assert_eq!(labels.len(), 7);
            for (index, text) in labels.iter().enumerate() {
                assert!((text.pos.x - left - 20.0).abs() < 0.1);
                assert_eq!(text.galley.job.sections[0].format.font_id, FontId::new(20.0, egui::FontFamily::Name("bold".into())));
                let center = text.pos.y + text.galley.size().y / 2.0;
                assert!((center - (128.5 + index as f32 * 50.0 + match index == 6 { true => 0.5, false => 0.0 })).abs() < 0.1);
            }
            let dividers = output.shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect) if rect.rect.height() == 1.0 && rect.fill == egui::Color32::from_rgba_unmultiplied(208, 217, 251, 41) => Some(rect.rect),
                _ => None,
            }).collect::<Vec<_>>();
            assert_eq!(dividers.len(), 6);
            assert_eq!(dividers[0].width(), row_width - 20.0);
            assert!(app.dialog.is_none());
            assert!(!texts(&output).contains("Refresh experiences"));
            assert!(!texts(&output).contains("Log In"));
        }
        let ctx = egui::Context::default();
        let mut app = offline_app(&ctx);
        app.more.use_reference_policy();
        app.go(Page::Settings);
        click_text(&mut app, &ctx, "Account Info");
        assert_eq!(app.page, Page::Settings);
        assert!(app.dialog.is_none() && !app.account.open);
        click_text(&mut app, &ctx, "Device Preferences");
        assert_eq!(app.page, Page::DevicePreferences);
        let output = frame(&mut app, &ctx, 1440.0);
        assert!(texts(&output).contains("Stop or reduce motion effects"));
        for (label, font) in [("Reduce motion", FontId::new(20.16, egui::FontFamily::Name("bold".into()))),
            ("Stop or reduce motion effects", FontId::proportional(15.12))] {
            let text = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == label => Some(text),
                _ => None,
            }).unwrap();
            assert_eq!(text.galley.job.sections[0].format.font_id, font);
        }
        assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text)
            if text.pos.x > 1200.0 && text.pos.y < 64.0)));
        let track = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Rect(rect) if rect.rect.size() == Vec2::new(44.0, 24.0) => Some(rect.rect),
            _ => None,
        }).unwrap();
        for (pressed, time) in [(true, 10.0), (false, 12.0)] {
            let mut output = ctx.run_ui(egui::RawInput {
                time: Some(time), screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 1000.0))),
                events: vec![egui::Event::PointerMoved(track.center()), egui::Event::PointerButton {
                    pos: track.center(), button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
                }], ..Default::default()
            }, |ui| app.render(ui));
            output.textures_delta.clear();
        }
        assert!(app.preferences.reduced_motion);
        assert_eq!(ctx.global_style().animation_time, 0.0);
        assert_eq!(serde_json::to_string(&app.preferences).unwrap(), "{\"reduced_motion\":true}");
        for pressed in [true, false] {
            input_frame(&mut app, &ctx, vec![egui::Event::Key {
                key: egui::Key::Enter, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE,
            }]);
        }
        assert!(!app.preferences.reduced_motion);
        assert!(ctx.global_style().animation_time > 0.0);
        for page in [Page::Settings, Page::More] {
            input_frame(&mut app, &ctx, vec![egui::Event::Key {
                key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
            }]);
            assert_eq!(app.page, page);
            input_frame(&mut app, &ctx, vec![egui::Event::Key {
                key: egui::Key::Escape, physical_key: None, pressed: false, repeat: false, modifiers: egui::Modifiers::NONE,
            }]);
        }
        assert!(!eframe::App::persist_egui_memory(&app));
        let mut touch = egui::RawInput { events: vec![egui::Event::Touch {
            device_id: egui::TouchDeviceId(1), id: egui::TouchId(1), phase: egui::TouchPhase::Start,
            pos: Pos2::new(200.0, 200.0), force: None,
        }], ..Default::default() };
        eframe::App::raw_input_hook(&mut app, &ctx, &mut touch);
        assert_eq!(ctx.options(|options| options.input_options.max_click_duration), egui::InputOptions::default().max_click_duration);
        eframe::App::raw_input_hook(&mut app, &ctx, &mut egui::RawInput::default());
        assert_eq!(ctx.options(|options| options.input_options.max_click_duration), f64::INFINITY);
    }

    #[test]
    fn about_uses_source_list_measurements_and_external_links_not_more_tiles_or_fake_version() {
        for (width, left, row_width) in [(1440.0, 240.0, 1024.0), (800.0, 124.0, 616.0)] {
            let ctx = egui::Context::default();
            let mut app = offline_app(&ctx);
            app.more.use_reference_policy();
            app.go(Page::About);
            frame(&mut app, &ctx, width);
            let output = frame(&mut app, &ctx, width);
            let labels = output.shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if ["About Us", "Careers", "Parents", "App Information"].contains(&text.galley.text()) => Some(text),
                _ => None,
            }).collect::<Vec<_>>();
            assert_eq!(labels.len(), 4);
            for (index, text) in labels.iter().enumerate() {
                assert!((text.pos.x - left - 20.0).abs() < 0.1, "{:?}", text.pos);
                let center = text.pos.y + text.galley.size().y / 2.0;
                assert!((center - (128.5 + index as f32 * 50.0 + match index == 3 { true => 0.5, false => 0.0 })).abs() < 0.1, "{center}");
                assert_eq!(text.galley.job.sections[0].format.font_id, FontId::new(20.0, egui::FontFamily::Name("bold".into())));
            }
            let dividers = output.shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect) if rect.fill == egui::Color32::from_rgba_unmultiplied(208, 217, 251, 41) && rect.rect.height() == 1.0 => Some(rect.rect),
                _ => None,
            }).collect::<Vec<_>>();
            assert_eq!(dividers.len(), 3);
            assert_eq!(dividers[0].width(), row_width - 20.0);
            assert!(!texts(&output).contains("0.748"));
            assert!(!texts(&output).contains("Log In"));
        }
        let ctx = egui::Context::default();
        let mut app = offline_app(&ctx);
        app.more.use_reference_policy();
        app.go(Page::More);
        frame(&mut app, &ctx, 1440.0);
        click_text(&mut app, &ctx, "About");
        assert_eq!(app.page, Page::About);
        assert!(app.dialog.is_none());
        for (label, url) in [("About Us", "https://www.roblox.com/info/about-us?locale="),
            ("Careers", "https://www.roblox.com/info/jobs?locale="), ("Parents", "https://www.roblox.com/info/parents?locale=")] {
            let output = frame(&mut app, &ctx, 1440.0);
            let position = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == label => Some(text.pos + text.galley.size() / 2.0),
                _ => None,
            }).unwrap();
            let click = |pressed| vec![egui::Event::PointerMoved(position), egui::Event::PointerButton {
                pos: position, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
            }];
            input_frame(&mut app, &ctx, click(true));
            let output = input_frame(&mut app, &ctx, click(false));
            assert!(output.platform_output.commands.contains(&egui::OutputCommand::OpenUrl(egui::OpenUrl::new_tab(url))));
            assert_eq!(app.page, Page::About);
            let output = input_frame(&mut app, &ctx, vec![egui::Event::Key {
                key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
            }]);
            assert!(output.platform_output.commands.contains(&egui::OutputCommand::OpenUrl(egui::OpenUrl::new_tab(url))));
            input_frame(&mut app, &ctx, vec![egui::Event::Key {
                key: egui::Key::Enter, physical_key: None, pressed: false, repeat: false, modifiers: egui::Modifiers::NONE,
            }]);
        }
        click_text(&mut app, &ctx, "App Information");
        assert_eq!(app.page, Page::AppInformation);
        assert!(app.dialog.is_none());
        input_frame(&mut app, &ctx, vec![egui::Event::Key {
            key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
        }]);
        assert_eq!(app.page, Page::About);
        for pressed in [true, false] {
            input_frame(&mut app, &ctx, vec![egui::Event::PointerMoved(Pos2::new(110.0, 32.0)), egui::Event::PointerButton {
                pos: Pos2::new(110.0, 32.0), button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
            }]);
        }
        assert_eq!(app.page, Page::More);
        click_text(&mut app, &ctx, "About");
        app.open_experience(&ctx, app.home.games[0].universe_id);
        input_frame(&mut app, &ctx, vec![egui::Event::Key {
            key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
        }]);
        assert_eq!(app.page, Page::About);
        app.dialog = Some(Dialog::Settings);
        input_frame(&mut app, &ctx, vec![egui::Event::Key {
            key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
        }]);
        assert_eq!(app.page, Page::About);
        assert!(app.dialog.is_none());
        input_frame(&mut app, &ctx, vec![egui::Event::Key {
            key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
        }]);
        assert_eq!(app.page, Page::More);
    }

    #[test]
    fn app_information_renders_actual_version_and_licenses_with_original_type_and_no_header_actions() {
        for (width, left, content_width) in [(1440.0, 240.0, 1024.0), (800.0, 124.0, 616.0)] {
            let ctx = egui::Context::default();
            let mut app = offline_app(&ctx);
            app.go(Page::AppInformation);
            frame(&mut app, &ctx, width);
            let output = frame(&mut app, &ctx, width);
            let text = texts(&output);
            assert!(text.contains(&format!("Version: {}", env!("CARGO_PKG_VERSION"))));
            assert!(text.contains("Licensing"));
            assert!(text.contains("Copyright (c) 2026 rsblox contributors"));
            assert!(!text.contains("0.748") && !text.contains("Client CoreScript Version") && !text.contains("Channel:"));
            let version = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text().starts_with("Version: ") => Some(text),
                _ => None,
            }).unwrap();
            assert!((version.pos.x - left).abs() < 0.1);
            assert_eq!(version.galley.job.sections.len(), 2);
            assert_eq!(version.galley.job.sections[0].format.color, TEXT);
            assert_eq!(version.galley.job.sections[1].format.color, MUTED);
            for section in &version.galley.job.sections {
                assert_eq!(section.format.font_id, FontId::proportional(18.0));
                assert_eq!(section.format.line_height, Some(20.0));
            }
            let license = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text().contains("Copyright (c) 2026 rsblox contributors") => Some(text),
                _ => None,
            }).unwrap();
            assert!((license.pos.x - left).abs() < 0.1);
            assert!(license.galley.size().x <= content_width);
            assert_eq!(license.galley.job.sections[0].format.font_id, FontId::proportional(15.0));
            assert_eq!(license.galley.job.sections[0].format.line_height, Some(18.0));
            assert_eq!(license.galley.job.sections[0].format.color, MUTED);
            let divider = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect) if rect.fill == egui::Color32::from_rgba_unmultiplied(208, 217, 251, 41) && rect.rect.height() == 1.0 => Some(rect.rect),
                _ => None,
            }).unwrap();
            assert_eq!(divider.width(), content_width);
            assert!((divider.top() - 140.0).abs() < 0.1);
            assert_eq!(output.shapes.iter().filter(|shape| matches!(&shape.shape, egui::Shape::Text(text) if text.pos.y < 64.0)).count(), 1);
        }
    }
    #[test]
    fn home_renders_at_desktop_and_small_window_sizes() {
        for width in [1440.0, 800.0, 480.0] {
            let ctx = egui::Context::default();
            let mut app = offline_app(&ctx);
            frame(&mut app, &ctx, width);
            let output = frame(&mut app, &ctx, width);
            let text = texts(&output);
            assert!(text.contains("Home"));
            assert!(text.contains("Connections"));
            assert!(text.contains("Continue"));
            for unwanted in ["Preview", "Sample connections", "not your", "not personalized", "independent Rust client", "Public selection"] {
                assert!(!text.contains(unwanted), "Unexpected UI disclaimer: {unwanted}");
            }
            if width >= 1000.0 {
                assert!(text.contains("Recommended For You"));
                assert!(text.contains("Offline"));
            }
            assert!(!app.home.loading);
        }
    }

    #[test]
    fn search_renders_matches_and_an_actionable_empty_state() {
        let ctx = egui::Context::default();
        let mut app = offline_app(&ctx);
        app.search = "blox fruits".into();
        frame(&mut app, &ctx, 1440.0);
        let output = frame(&mut app, &ctx, 1440.0);
        assert!(texts(&output).contains("Blox Fruits"));
        assert!(!texts(&output).contains("Brookhaven RP"));
        app.search = "does-not-exist".into();
        frame(&mut app, &ctx, 1440.0);
        assert!(texts(&frame(&mut app, &ctx, 1440.0)).contains("No experiences found"));
    }

    #[test]
    fn navigation_clears_filters_and_details_do_not_claim_play_is_ready() {
        let ctx = egui::Context::default();
        let mut app = offline_app(&ctx);
        app.search = "query".into();
        app.category = "Shooter".into();
        app.go(Page::Charts);
        assert_eq!(app.page, Page::Charts);
        assert!(app.search.is_empty());
        assert_eq!(app.category, "All");
        app.open_experience(&ctx, app.home.games[0].universe_id);
        frame(&mut app, &ctx, 1440.0);
        let output = frame(&mut app, &ctx, 1440.0);
        assert!(texts(&output).contains("Play"));
        assert!(texts(&output).contains("View on Roblox"));
        assert!(!texts(&output).contains("not implemented"));
    }

    #[test]
    fn thumbnail_click_opens_full_content_page_and_back_restores_home() {
        let ctx = egui::Context::default();
        let mut app = offline_app(&ctx);
        frame(&mut app, &ctx, 1440.0);
        let output = frame(&mut app, &ctx, 1440.0);
        let position = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "Brookhaven RP" => Some(text.pos + Vec2::new(70.0, -80.0)),
            _ => None,
        }).unwrap();
        for pressed in [true, false] {
            input_frame(&mut app, &ctx, vec![egui::Event::PointerMoved(position), egui::Event::PointerButton {
                pos: position, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
            }]);
        }
        assert_eq!(app.page, Page::Experience);
        let output = frame(&mut app, &ctx, 1440.0);
        let text = texts(&output);
        for tab in ["About", "Store", "Servers", "Description"] { assert!(text.contains(tab)); }
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Rect(rect) if rect.fill == HOVER && rect.rect.width() > 600.0 && rect.rect.height() > 300.0)));
        assert!(app.dialog.is_none());
        click_text(&mut app, &ctx, "‹  Back");
        assert_eq!(app.page, Page::Home);
    }

    fn input_frame(app: &mut ClientApp, ctx: &egui::Context, events: Vec<egui::Event>) -> egui::FullOutput {
        let mut output = ctx.run_ui(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 1000.0))),
            events,
            ..Default::default()
        }, |ui| app.render(ui));
        output.textures_delta.clear();
        output
    }

    fn click_text(app: &mut ClientApp, ctx: &egui::Context, label: &str) {
        let output = frame(app, ctx, 1440.0);
        let position = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == label => Some(text.pos + text.galley.size() * 0.5),
            _ => None,
        }).unwrap_or_else(|| panic!("Missing clickable text: {label}"));
        for pressed in [true, false] {
            input_frame(app, ctx, vec![
                egui::Event::PointerMoved(position),
                egui::Event::PointerButton {
                    pos: position,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
    }

    #[test]
    fn real_pointer_and_keyboard_events_drive_the_homepage() {
        let ctx = egui::Context::default();
        let mut app = offline_app(&ctx);
        frame(&mut app, &ctx, 1440.0);
        frame(&mut app, &ctx, 1440.0);
        click_text(&mut app, &ctx, "Charts");
        assert_eq!(app.page, Page::Charts);
        click_text(&mut app, &ctx, "See All  ›");
        click_text(&mut app, &ctx, "Shooter");
        assert_eq!(app.category, "Shooter");
        click_text(&mut app, &ctx, "Home");
        assert_eq!(app.page, Page::Home);
        assert_eq!(app.category, "All");
        click_text(&mut app, &ctx, "Brookhaven RP");
        assert_eq!(app.page, Page::Experience);
        assert_eq!(app.details.game.as_ref().unwrap().universe_id, 1686885941);
        input_frame(&mut app, &ctx, vec![egui::Event::Key {
            key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        assert!(app.dialog.is_none());
        click_text(&mut app, &ctx, "See All  ›");
        assert_eq!(app.page, Page::All);
        click_text(&mut app, &ctx, "More");
        assert_eq!(app.page, Page::More);
        assert!(app.dialog.is_none());
        app.more.use_reference_policy();
        frame(&mut app, &ctx, 1440.0);
        click_text(&mut app, &ctx, "Settings");
        assert_eq!(app.page, Page::Settings);
        for pressed in [true, false] {
            input_frame(&mut app, &ctx, vec![egui::Event::PointerMoved(Pos2::new(32.0, 960.0)), egui::Event::PointerButton {
                pos: Pos2::new(32.0, 960.0), button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
            }]);
        }
        assert_eq!(app.dialog, Some(Dialog::Settings));
        click_text(&mut app, &ctx, "Show Connections");
        assert!(!app.show_preview);
        click_text(&mut app, &ctx, "Close");
        assert!(app.dialog.is_none());
        app.go(Page::Home);
        input_frame(&mut app, &ctx, vec![egui::Event::Key {
            key: egui::Key::K, physical_key: None, pressed: true, repeat: false,
            modifiers: egui::Modifiers::CTRL,
        }]);
        input_frame(&mut app, &ctx, vec![egui::Event::Text("blox fruits".into())]);
        assert_eq!(app.search, "blox fruits");
        app.search = "does-not-exist".into();
        frame(&mut app, &ctx, 1440.0);
        click_text(&mut app, &ctx, "Clear search and filters");
        assert!(app.search.is_empty());
    }
    #[test]
    fn avatar_navigation_and_account_dialog_receive_real_pointer_events() {
        let ctx = egui::Context::default();
        let mut app = offline_app(&ctx);
        frame(&mut app, &ctx, 1440.0);
        frame(&mut app, &ctx, 1440.0);
        click_text(&mut app, &ctx, "Avatar");
        assert_eq!(app.page, Page::Avatar);
        assert!(texts(&frame(&mut app, &ctx, 1440.0)).contains("Currently Wearing"));
        click_text(&mut app, &ctx, "Characters");
        assert!(texts(&frame(&mut app, &ctx, 1440.0)).contains("Saved characters"));
        click_text(&mut app, &ctx, "Customize");
        click_text(&mut app, &ctx, "Head & Body");
        assert!(texts(&frame(&mut app, &ctx, 1440.0)).contains("Skin Tone"));
        click_text(&mut app, &ctx, "Log In");
        assert!(app.account.open);
        assert!(texts(&frame(&mut app, &ctx, 1440.0)).contains("Log in to Roblox"));
        click_text(&mut app, &ctx, "Close");
        assert!(!app.account.open);
    }
}
