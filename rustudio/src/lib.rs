#[cfg(target_os = "android")]
mod android;
mod account;
pub mod account_tool;
mod avatar_api;
mod avatar_ui;
#[cfg(not(target_os = "android"))]
mod avatar_photo_assets;
#[cfg(not(target_os = "android"))]
mod avatar_photo_scene;
#[cfg(not(target_os = "android"))]
mod avatar_photo;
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
mod search;
mod profile;
mod profile_qr;
#[cfg(not(target_os = "android"))]
mod web_report;

pub use connections_api::SocialList;
use catalog::Experience;
use egui::{Align2, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};
use style::{bold, icon};
#[cfg(test)]
use style::{HOVER, MUTED, TEXT};

#[derive(Default)]
pub struct LaunchOptions {
    pub offline: bool,
    pub screenshot: Option<PathBuf>,
    pub avatar: bool,
    pub device_preferences: bool,
    pub theme: Option<egui::ThemePreference>,
    pub avatar_user: Option<u64>,
    pub login: bool,
    pub session_env: Option<PathBuf>,
    pub experience: Option<u64>,
    pub profile: Option<u64>,
    pub profile_list: Option<SocialList>,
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
    Profile,
    ProfileQr,
    #[cfg(not(target_os = "android"))]
    ProfilePhoto,
    PublicAvatar,
    Experience,
    More,
    About,
    SafetySupport,
    AppInformation,
    Settings,
    DevicePreferences,
    #[cfg(not(target_os = "android"))]
    Report,
    #[cfg(not(target_os = "android"))]
    Username,
    #[cfg(not(target_os = "android"))]
    Inventory,
    #[cfg(not(target_os = "android"))]
    Favorites,
}

#[derive(Clone, Debug, PartialEq)]
enum Dialog {
    Settings,
    LogOut,
}

enum ProfileOrigin {
    Experience(Box<experience::Details>, Page),
    PublicAvatar(Box<avatar_ui::AvatarEditor>),
    Avatar(bool),
}

struct ProfileExcursion {
    profile: profile::Profile,
    history: Vec<profile::Profile>,
    return_to: Page,
    origin: ProfileOrigin,
}

pub struct ClientApp {
    account: account::Account,
    avatar: avatar_ui::AvatarEditor,
    connections: connections::Connections,
    profile: profile::Profile,
    profile_qr: Option<profile_qr::ProfileQr>,
    #[cfg(not(target_os = "android"))]
    profile_photo: Option<avatar_photo::Photo>,
    public_avatar: avatar_ui::AvatarEditor,
    profile_return: Page,
    profile_history: Vec<profile::Profile>,
    profile_excursions: Vec<ProfileExcursion>,
    avatar_from_profile: bool,
    navigation_user: Option<u64>,
    navigation_headshot: Option<egui::TextureHandle>,
    navigation_headshot_rx: Option<Receiver<Option<egui::ColorImage>>>,
    details: experience::Details,
    more: more::More,
    preferences: settings::Preferences,
    detail_return: Page,
    options: LaunchOptions,
    page: Page,
    search: String,
    search_suggestions: search::Suggestions,
    category: String,
    home: catalog::Feed,
    charts: catalog::Feed,
    search_feed: catalog::Feed,
    search_requested: String,
    search_dispatched: String,
    all_source: Page,
    collection: Option<String>,
    dialog: Option<Dialog>,
    started: Instant,
    screenshot_requested: bool,
    show_preview: bool,
    log_export: Option<Receiver<account::Result<String>>>,
    log_status: Option<String>,
    #[cfg(not(target_os = "android"))]
    web_report: Option<web_report::ProfileBrowser>,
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
        let mut account = account::Account::new(ctx, options.offline || options.avatar_user.is_some() || options.session_env.is_some());
        account.open = options.login;
        if !options.offline && options.avatar_user.is_none()
            && let Some(path) = &options.session_env {
            account.import_env(ctx, path.clone());
            account.open = true;
        }
        let mut avatar = avatar_ui::AvatarEditor::new(options.offline);
        if let Some(user) = options.avatar_user { avatar.preview_user(ctx, user); }
        let home = catalog::Feed::new(options.offline);
        let charts = catalog::Feed::new(options.offline);
        let search_feed = catalog::Feed::new(options.offline);
        let mut app = Self {
            account,
            avatar,
            connections: connections::Connections::new(options.offline),
            profile: profile::Profile::new(options.offline), profile_return: Page::Home,
            profile_qr: None,
            #[cfg(not(target_os = "android"))]
            profile_photo: None,
            profile_history: Vec::new(),
            profile_excursions: Vec::new(),
            public_avatar: avatar_ui::AvatarEditor::new(options.offline),
            avatar_from_profile: false,
            navigation_user: None, navigation_headshot: None, navigation_headshot_rx: None,
            details: experience::Details::new(options.offline),
            more: more::More::new(options.offline),
            preferences: settings::Preferences::default(),
            detail_return: Page::Home,
            page: match (options.device_preferences, options.avatar || options.avatar_user.is_some()) {
                (true, _) => Page::DevicePreferences,
                (_, true) => Page::Avatar,
                _ => Page::Home,
            },
            options,
            search: String::new(),
            search_suggestions: search::Suggestions::default(),
            category: "All".into(),
            home, charts, all_source: Page::Home, collection: None,
            search_feed, search_requested: String::new(),
            search_dispatched: String::new(),
            dialog: None,
            started: Instant::now(),
            screenshot_requested: false,
            show_preview: true,
            log_export: None,
            log_status: None,
            #[cfg(not(target_os = "android"))]
            web_report: None,
        };
        if let Some(id) = app.options.experience { app.open_experience(ctx, id); }
        if let Some(user) = app.options.profile {
            app.open_profile(ctx, user);
            if let Some(list) = app.options.profile_list { app.profile.open_social(list); }
        }
        if !app.options.offline {
            app.refresh(ctx);
        }
        app
    }

    fn refresh(&mut self, ctx: &egui::Context) {
        self.feed_mut().refresh(ctx);
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let user = self.account.session.as_ref().map(|session| session.profile.id);
        self.preferences.set_user(ctx, user);
        if !self.account.busy && let Some(theme) = self.options.theme.take() {
            self.preferences.select_color_mode(ctx, match theme {
                egui::ThemePreference::System => settings::ColorMode::System,
                egui::ThemePreference::Dark => settings::ColorMode::Dark,
                egui::ThemePreference::Light => settings::ColorMode::Light,
            });
        }
        if self.navigation_user != user {
            self.search_suggestions.close();
            self.navigation_user = user;
            self.navigation_headshot = None;
            self.navigation_headshot_rx = None;
            if let Some(user) = user && !self.options.offline {
                let (tx, rx) = mpsc::channel();
                self.navigation_headshot_rx = Some(rx);
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    let image = connections_api::headshots(&[user], 48).into_iter().next().map(|(_, image)| image);
                    let _ = tx.send(image);
                    ctx.request_repaint();
                });
            }
        }
        if let Some(receiver) = &self.navigation_headshot_rx && let Ok(image) = receiver.try_recv() {
            self.navigation_headshot = image.map(|image| ctx.load_texture("navigation-headshot", image, Default::default()));
            self.navigation_headshot_rx = None;
        }
        if let Some(export) = &self.log_export && let Ok(result) = export.try_recv() {
            self.log_status = Some(result.unwrap_or_else(|error| error));
            self.log_export = None;
        }
        self.home.poll(ctx);
        self.charts.poll(ctx);
        self.search_feed.poll(ctx);
        let mut profiles = std::iter::once(&mut self.profile)
            .chain(&mut self.profile_history)
            .chain(self.profile_excursions.iter_mut().flat_map(|excursion| std::iter::once(&mut excursion.profile).chain(&mut excursion.history)))
            .collect::<Vec<_>>();
        for profile in &mut profiles { profile.sync_session(self.account.session.clone()); }
        profiles[0].poll(ctx);
        for profile in profiles.iter_mut().skip(1) { profile.poll_cached(ctx); }
        let renamed = profiles.iter_mut().enumerate().filter_map(|(index, profile)| {
            profile.take_alias_change().then(|| (index, profile.user_id().unwrap()))
        }).collect::<Vec<_>>();
        for (index, profile) in profiles.iter_mut().enumerate() {
            profile.sync_session(self.account.session.clone());
            for (source, user) in &renamed {
                if index != *source { profile.invalidate_names(*user); }
            }
        }
        for excursion in &mut self.profile_excursions {
            match &mut excursion.origin {
                ProfileOrigin::Experience(details, _) => {
                    details.sync_session(ctx, self.account.session.clone());
                    details.poll(ctx);
                }
                ProfileOrigin::PublicAvatar(avatar) => avatar.poll(ctx, self.account.session.clone()),
                ProfileOrigin::Avatar(_) => {},
            }
        }
    }

    fn search_query(&self) -> &str {
        match self.options.offline { true => self.search.trim(), false => &self.search_requested }
    }

    fn open_profile(&mut self, ctx: &egui::Context, user: u64) {
        #[cfg(not(target_os = "android"))]
        self.close_report(ctx);
        match self.page {
            Page::Profile | Page::ProfileQr => {
                if self.profile.user_id() != Some(user) || self.profile.is_drilldown() {
                    let previous = std::mem::replace(&mut self.profile, profile::Profile::new(self.options.offline));
                    self.profile_history.push(previous);
                }
            }
            Page::Experience | Page::PublicAvatar | Page::Avatar => {
                let origin = match self.page {
                    Page::Experience => ProfileOrigin::Experience(Box::new(std::mem::replace(&mut self.details, experience::Details::new(self.options.offline))), self.detail_return),
                    Page::PublicAvatar => ProfileOrigin::PublicAvatar(Box::new(std::mem::replace(&mut self.public_avatar, avatar_ui::AvatarEditor::new(self.options.offline)))),
                    Page::Avatar => ProfileOrigin::Avatar(self.avatar_from_profile),
                    _ => unreachable!(),
                };
                self.profile_excursions.push(ProfileExcursion {
                    profile: std::mem::replace(&mut self.profile, profile::Profile::new(self.options.offline)),
                    history: std::mem::take(&mut self.profile_history),
                    return_to: self.profile_return,
                    origin,
                });
                self.profile_return = self.page;
            }
            _ => {
                self.profile_return = self.page;
                self.profile_history.clear();
            }
        }
        self.go(Page::Profile);
        self.profile.open(ctx, user);
    }

    #[cfg(not(target_os = "android"))]
    fn close_report(&mut self, ctx: &egui::Context) {
        if let Some(browser) = self.web_report.take()
            && browser.purpose == web_report::Purpose::Username
            && self.account.session.as_ref().is_some_and(|session| std::sync::Arc::ptr_eq(session, &browser.session)) {
            self.profile.resume_username(ctx, browser.session_cookie());
        }
        if matches!(self.page, Page::Report | Page::Username | Page::Inventory | Page::Favorites) { self.page = Page::Profile; }
    }

    fn back_profile(&mut self) {
        if self.profile.close_drilldown() { return; }
        if let Some(previous) = self.profile_history.pop() {
            self.profile = previous;
            self.page = Page::Profile;
            return;
        }
        if let Some(excursion) = self.profile_excursions.pop() {
            self.profile = excursion.profile;
            self.profile_history = excursion.history;
            self.profile_return = excursion.return_to;
            match excursion.origin {
                ProfileOrigin::Experience(details, return_to) => {
                    self.details = *details;
                    self.detail_return = return_to;
                    self.page = Page::Experience;
                }
                ProfileOrigin::PublicAvatar(avatar) => {
                    self.public_avatar = *avatar;
                    self.page = Page::PublicAvatar;
                }
                ProfileOrigin::Avatar(from_profile) => {
                    self.avatar_from_profile = from_profile;
                    self.page = Page::Avatar;
                }
            }
            return;
        }
        self.page = self.profile_return;
    }

    fn open_experience(&mut self, ctx: &egui::Context, id: u64) {
        if self.page == Page::ProfileQr { self.go(Page::Profile); }
        let game = self.profile.experience(id).filter(|_| self.page == Page::Profile)
            .or_else(|| self.home.games.iter().chain(&self.charts.games).chain(&self.search_feed.games).find(|game| game.universe_id == id)).cloned()
            .unwrap_or_else(|| Experience { universe_id: id, place_id: 0, name: "Loading…".into(), creator: String::new(),
                description: String::new(), playing: None, rating: None, genre: String::new() });
        self.detail_return = self.page;
        self.page = Page::Experience;
        self.dialog = None;
        self.details.open(ctx, game);
    }

    fn go(&mut self, page: Page) {
        #[cfg(not(target_os = "android"))]
        if page != Page::ProfilePhoto { self.profile_photo = None; }
        if page != Page::ProfileQr { self.profile_qr = None; }
        match page {
            Page::Profile | Page::Avatar | Page::PublicAvatar | Page::ProfileQr => {},
            #[cfg(not(target_os = "android"))]
            Page::Report | Page::Username | Page::Inventory | Page::Favorites => {},
            _ => self.profile_excursions.clear(),
        }
        self.page = page;
        self.avatar_from_profile = false;
        if page == Page::Home || page == Page::Charts { self.all_source = page; }
        self.search.clear();
        self.search_suggestions.close();
        self.search_requested.clear();
        self.search_dispatched.clear();
        self.search_feed.prepare_search();
        self.category = "All".into();
        self.collection = None;
        self.dialog = None;
    }

    fn feed(&self) -> &catalog::Feed {
        if !self.options.offline && !self.search_query().is_empty() { return &self.search_feed; }
        if self.page == Page::Charts || (self.page == Page::All && self.all_source == Page::Charts) { return &self.charts }
        &self.home
    }
    fn feed_mut(&mut self) -> &mut catalog::Feed {
        if !self.options.offline && !self.search_query().is_empty() { return &mut self.search_feed; }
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
        self.avatar.poll(&ctx, None);
        self.public_avatar.poll(&ctx, self.account.session.clone());
        self.connections.sync_session(&ctx, self.account.session.clone());
        self.connections.poll(&ctx);
        self.details.sync_session(&ctx, self.account.session.clone());
        self.details.poll(&ctx);
        self.more.sync_session(self.account.session.clone());
        self.more.poll();
        #[cfg(not(target_os = "android"))]
        if let Some(photo) = &mut self.profile_photo
            && !photo.same_session(self.account.session.as_ref()) {
            self.profile_photo = None;
            if self.page == Page::ProfilePhoto { self.page = Page::Profile; }
        }
        #[cfg(not(target_os = "android"))]
        if let Some(photo) = &mut self.profile_photo {
            photo.poll(&ctx);
            if photo.take_saved_notice() { self.profile.refresh_photo(&ctx); }
        }
        if let Some(qr) = &mut self.profile_qr {
            qr.sync_session(self.account.session.clone());
            qr.poll(&ctx);
        }
        if egui::Popup::is_any_open(&ctx) && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            egui::Popup::close_all(&ctx);
        }
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.search_suggestions.close();
            ctx.memory_mut(|memory| memory.surrender_focus(egui::Id::new("experience-search")));
            let closed_profile_dialog = self.page == Page::Profile && self.profile.close_dialog();
            if self.dialog.is_none() && !self.account.open && !closed_profile_dialog {
                match self.page {
                    #[cfg(not(target_os = "android"))]
                    Page::Report | Page::Username | Page::Inventory | Page::Favorites => self.close_report(&ctx),
                    Page::Experience => self.page = self.detail_return,
                    Page::Profile => self.back_profile(),
                    Page::PublicAvatar => self.page = Page::Profile,
                    Page::ProfileQr => self.go(Page::Profile),
                    #[cfg(not(target_os = "android"))]
                    Page::ProfilePhoto => {
                        if self.profile_photo.as_mut().unwrap().back() { self.go(Page::Profile); }
                    }
                    Page::Avatar if self.avatar_from_profile => self.go(Page::Profile),
                    Page::About => self.go(Page::More),
                    Page::SafetySupport => self.go(Page::More),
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
            match self.options.offline {
                true => self.search.clear(),
                false => self.search.clone_from(&self.search_requested),
            }
        }
        self.navigation(ui);
        self.top_bar(ui);
        if !self.options.offline {
            if self.search_feed.set_search_session(self.account.session.clone()) {
                self.search_dispatched.clear();
                self.search_feed.prepare_search();
            }
            if !self.search_requested.is_empty() && self.search_dispatched != self.search_requested {
                self.category = "All".into();
                self.search_feed.prepare_search();
                self.search_dispatched.clone_from(&self.search_requested);
                self.search_feed.search(&ctx, &self.search_requested, self.account.session.clone());
            }
        }
        if self.page == Page::Avatar && !self.search_query().is_empty() {
            self.profile_excursions.clear();
            self.page = Page::All;
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(style::colors(ui.ctx()).background).inner_margin(match self.page {
                #[cfg(not(target_os = "android"))]
                Page::ProfilePhoto => egui::Margin::ZERO,
                Page::More | Page::About | Page::SafetySupport | Page::AppInformation | Page::Settings | Page::DevicePreferences => egui::Margin::ZERO,
                _ => egui::Margin::symmetric(32, 22),
            }))
            .show(ui, |ui| {
                #[cfg(not(target_os = "android"))]
                if self.page == Page::ProfilePhoto { self.content(ui); return; }
                #[cfg(not(target_os = "android"))]
                if matches!(self.page, Page::Report | Page::Username | Page::Inventory | Page::Favorites) {
                    if self.web_report.as_mut().unwrap().show(ui) { self.close_report(ui.ctx()); }
                    return;
                }
                let detail = (self.page == Page::Experience).then(|| self.details.scroll_id());
                let profile = (self.page == Page::Profile).then(|| self.profile.scroll_id());
                egui::ScrollArea::vertical().id_salt(("page", self.page as u8, self.search_query().is_empty(), detail, self.collection.as_deref(), profile))
                    .auto_shrink([false, false]).show(ui, |ui| self.content(ui));
            });
        self.home.fetch_images(&ctx);
        self.charts.fetch_images(&ctx);
        self.search_feed.fetch_images(&ctx);
        self.show_dialog(&ctx);
        self.account.show(&ctx, self.options.offline);
        #[cfg(not(target_os = "android"))]
        if self.web_report.as_ref().is_some_and(|report| !matches!(self.page, Page::Report | Page::Username | Page::Inventory | Page::Favorites) || report.closed()
            || !self.account.session.as_ref().is_some_and(|session| std::sync::Arc::ptr_eq(session, &report.session))) {
            self.close_report(&ctx);
        }
        if let Some(user) = self.connections.profile_request.take() { self.open_profile(&ctx, user); }
    }

    fn navigation(&mut self, ui: &mut egui::Ui) {
        #[cfg(not(target_os = "android"))]
        if self.page == Page::ProfilePhoto { return; }
        egui::Panel::left("navigation").exact_size(64.0).resizable(false).show_separator_line(false)
            .frame(egui::Frame::new().fill(style::colors(ui.ctx()).background).inner_margin(egui::Margin::same(6)))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 48.0), Sense::click());
                style::logo(ui.painter(), rect.center(), 27.0, style::colors(ui.ctx()).background);
                if response.on_hover_text("rsblox Home").clicked() {
                    self.go(Page::Home);
                }
                ui.add_space(16.0);
                for (name, glyph, active) in [
                    ("Home", "home", self.page == Page::Home),
                    ("Charts", "charts", self.page == Page::Charts || self.page == Page::All),
                    ("Avatar", "avatar", self.page == Page::Avatar),
                    ("Party", "party", false),
                    ("More", "more", matches!(self.page, Page::More | Page::About | Page::SafetySupport | Page::AppInformation | Page::Settings | Page::DevicePreferences)),
                ] {
                    ui.add_enabled_ui(name != "Party", |ui| {
                        // NavigationTab stacked: icon 28, line 14, gap 4, top/bottom padding 8.
                        let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 62.0), Sense::click());
                        let state = match (response.is_pointer_button_down_on(), response.hovered() || response.has_focus()) {
                            (true, _) => style::colors(ui.ctx()).state_press,
                            (false, true) => style::colors(ui.ctx()).state_hover,
                            _ => egui::Color32::TRANSPARENT,
                        };
                        ui.painter().rect_filled(rect, 8, state);
                        let color = match active { true => style::colors(ui.ctx()).text, false => style::colors(ui.ctx()).content };
                        let icon_rect = Rect::from_center_size(rect.center_top() + Vec2::new(0.0, 22.0), Vec2::splat(28.0));
                        match name {
                            "Avatar" => {
                                let portrait = Rect::from_center_size(icon_rect.center(), Vec2::splat(36.0));
                                ui.painter().circle_filled(portrait.center(), 18.0, egui::Color32::from_rgb(57, 59, 61));
                                if let Some(image) = &self.navigation_headshot {
                                    egui::Image::new(image).corner_radius(18).paint_at(ui, portrait);
                                }
                                if self.navigation_headshot_rx.is_some() { skeleton(ui, portrait, 18); }
                            }
                            _ => style::icon_variant(ui.painter(), icon_rect, glyph, color, active),
                        }
                        ui.painter().text(rect.center_bottom() - Vec2::new(0.0, 15.0), Align2::CENTER_CENTER, name, FontId::new(13.0, egui::FontFamily::Name("medium".into())), color);
                        if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            self.profile_excursions.clear();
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
                    ui.label(RichText::new("rsblox").size(11.0).color(style::colors(ui.ctx()).muted));
                    if style::icon_button(ui, "settings", "Settings").clicked() {
                        self.dialog = Some(Dialog::Settings);
                    }
                });
            });
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        #[cfg(not(target_os = "android"))]
        if self.page == Page::ProfilePhoto { return; }
        egui::Panel::top("top-bar").exact_size(64.0).resizable(false).show_separator_line(false)
            .frame(egui::Frame::new().fill(style::colors(ui.ctx()).background).inner_margin(egui::Margin::symmetric(32, 12)))
            .show(ui, |ui| {
                if matches!(self.page, Page::About | Page::SafetySupport | Page::AppInformation | Page::Settings | Page::DevicePreferences) {
                    if about::header(ui, matches!(self.page, Page::About | Page::SafetySupport | Page::Settings)) {
                        self.go(match self.page { Page::AppInformation => Page::About, Page::DevicePreferences => Page::Settings, _ => Page::More });
                    }
                    return;
                }
                ui.horizontal_centered(|ui| {
                    let narrow = ui.available_width() < 700.0;
                    let label = self.account.session.as_ref()
                        .map(|session| session.username().chars().take(match narrow { true => 8, false => 16 }).collect::<String>())
                        .unwrap_or_else(|| "Log In".into());
                    let account_width = ui.painter().layout_no_wrap(label.clone(), FontId::new(14.0, egui::FontFamily::Name("bold".into())), style::colors(ui.ctx()).text).size().x + 28.0;
                    let reserved = account_width.max(84.0) + match narrow { true => 16.0, false => 166.0 };
                    let width = (ui.available_width() - reserved).clamp(170.0, 720.0);
                    match self.search_suggestions.show(ui, &mut self.search, width, self.options.offline, self.account.session.clone()) {
                        Some(search::Action::Confirm(query)) => {
                            let query = query.trim();
                            if !query.is_empty() && query != self.search_requested {
                                self.search = query.to_owned();
                                self.search_requested = query.to_owned();
                                self.collection = None;
                                self.profile_excursions.clear();
                                self.page = Page::All;
                            }
                        },
                        Some(search::Action::Cancel) => match self.options.offline {
                            true => self.search.clear(),
                            false => self.search.clone_from(&self.search_requested),
                        },
                        None => {},
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(egui::Button::new(bold(label, 14.0).color(style::colors(ui.ctx()).background)).fill(style::colors(ui.ctx()).text).min_size(Vec2::new(84.0, 36.0))).clicked() {
                            if let Some(session) = &self.account.session {
                                self.open_profile(ui.ctx(), session.profile.id);
                                return;
                            }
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
                Some(more::Item::SafetySupport) => self.go(Page::SafetySupport),
                Some(more::Item::CreateGames) => ui.ctx().open_url(egui::OpenUrl::new_tab(format!(
                    "https://create.roblox.com/?utm_content=more_page&utm_source=UAP&utm_app_version={}&utm_app_id=unknown&utm_btid=0",
                    env!("CARGO_PKG_VERSION")
                ))),
                Some(more::Item::Terms) => ui.ctx().open_url(egui::OpenUrl::new_tab(self.more.terms_url())),
                Some(more::Item::GiftCards) => ui.ctx().open_url(egui::OpenUrl::new_tab(self.more.gift_cards_url().to_string())),
                Some(more::Item::LogOut) => self.dialog = Some(Dialog::LogOut),
                _ => {},
            }
            return;
        }
        if self.page == Page::SafetySupport {
            if menu_list::show(ui, "safety-support-row", &[("Help", true), ("Report and Appeals", false)]) == Some(0) {
                ui.ctx().open_url(egui::OpenUrl::new_tab("https://www.roblox.com/help"));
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
            if let Some(user) = self.details.profile_request.take() { self.open_profile(ui.ctx(), user); }
            return;
        }
        if self.page == Page::ProfileQr {
            if ui.button("‹ Back").clicked() { self.go(Page::Profile); return; }
            ui.add_space(20.0);
            ui.label(bold("QR Code", 28.0));
            ui.add_space(24.0);
            if self.account.session.is_some() && self.more.show_status(ui, 0.0) { return; }
            if self.account.session.is_some() && !self.more.profile_qr_enabled() {
                ui.label("QR code is unavailable.");
                return;
            }
            let portrait = self.account.session.as_ref().filter(|session| self.profile.user_id() == Some(session.profile.id))
                .and_then(|_| self.profile.portrait());
            if self.profile_qr.as_mut().unwrap().show(ui, portrait) { self.account.open = true; }
            return;
        }
        #[cfg(not(target_os = "android"))]
        if self.page == Page::ProfilePhoto {
            if self.profile_photo.as_mut().unwrap().show(ui) { self.go(Page::Profile); }
            return;
        }
        if self.page == Page::Profile {
            match self.profile.show(ui, self.account.session.as_ref()) {
                Some(profile::Action::Back) => self.back_profile(),
                Some(profile::Action::Profile(user)) => self.open_profile(ui.ctx(), user),
                Some(profile::Action::Login) => self.account.open = true,
                #[cfg(not(target_os = "android"))]
                Some(profile::Action::EditPhoto) => {
                    self.go(Page::ProfilePhoto);
                    self.profile_photo = Some(avatar_photo::Photo::new(ui.ctx(), self.account.session.clone().unwrap()));
                }
                Some(profile::Action::QrCode) => {
                    self.go(Page::ProfileQr);
                    let mut qr = profile_qr::ProfileQr::default();
                    qr.sync_session(self.account.session.clone());
                    self.profile_qr = Some(qr);
                }
                Some(profile::Action::Experience(id)) => self.open_experience(ui.ctx(), id),
                #[cfg(not(target_os = "android"))]
                Some(profile::Action::Report(user)) => {
                    self.go(Page::Report);
                    self.web_report = Some(web_report::ProfileBrowser::new(web_report::Purpose::Report(user), self.account.session.as_ref().unwrap().clone()));
                }
                #[cfg(not(target_os = "android"))]
                Some(profile::Action::Username) => {
                    self.go(Page::Username);
                    self.web_report = Some(web_report::ProfileBrowser::new(web_report::Purpose::Username, self.account.session.as_ref().unwrap().clone()));
                }
                #[cfg(not(target_os = "android"))]
                Some(profile::Action::Inventory(user)) => {
                    self.go(Page::Inventory);
                    self.web_report = Some(web_report::ProfileBrowser::new(web_report::Purpose::Inventory(user), self.account.session.as_ref().unwrap().clone()));
                }
                #[cfg(not(target_os = "android"))]
                Some(profile::Action::Favorites(user)) => {
                    self.go(Page::Favorites);
                    self.web_report = Some(web_report::ProfileBrowser::new(web_report::Purpose::Favorites(user), self.account.session.as_ref().unwrap().clone()));
                }
                Some(profile::Action::EditEmotes) => {
                    self.avatar.open_emotes();
                    self.go(Page::Avatar);
                    self.avatar_from_profile = true;
                }
                Some(profile::Action::SwitchAvatar) => {
                    self.avatar.open_characters();
                    self.go(Page::Avatar);
                    self.avatar_from_profile = true;
                }
                Some(profile::Action::Avatar(user)) => {
                    if self.account.session.as_ref().is_some_and(|session| session.profile.id == user) {
                        self.go(Page::Avatar);
                        self.avatar_from_profile = true;
                        return;
                    }
                    self.public_avatar.preview_user(ui.ctx(), user);
                    self.public_avatar.viewer.three_dimensional = self.account.session.is_some();
                    self.go(Page::PublicAvatar);
                }
                None => {},
            }
            return;
        }
        if self.page == Page::PublicAvatar {
            if ui.button("‹ Back").clicked() { self.page = Page::Profile; }
            if self.public_avatar.show(ui) { self.account.open = true; }
            return;
        }
        if self.page == Page::Connections {
            if self.connections.show(ui) { self.account.open = true; }
            return;
        }
        if self.page == Page::Avatar {
            if self.avatar_from_profile && ui.button("‹ Back").clicked() { self.go(Page::Profile); }
            if self.avatar.show(ui) { self.account.open = true; }
            return;
        }
        if self.search_query().is_empty() || self.options.offline { self.feed_mut().ensure_loaded(ui.ctx()); }
        let searching = !self.search_query().is_empty();
        let title = match searching {
            true => "Search",
            false => match self.page {
                Page::Home => "Home", Page::Charts => "Charts",
                Page::All => self.collection.as_ref().and_then(|id| self.feed().collections.iter().find(|collection| collection.id == *id)).map(|collection| collection.title.as_str()).unwrap_or("Experiences"),
                #[cfg(not(target_os = "android"))]
                Page::ProfilePhoto => "Edit Profile Picture",
                #[cfg(not(target_os = "android"))]
                Page::Report => "Report",
                #[cfg(not(target_os = "android"))]
                Page::Username => "Username",
                #[cfg(not(target_os = "android"))]
                Page::Inventory => "Inventory",
                #[cfg(not(target_os = "android"))]
                Page::Favorites => "Favorites",
                Page::Avatar | Page::PublicAvatar => "Avatar", Page::Connections => "Connections", Page::Profile => "Profile", Page::ProfileQr => "QR Code", Page::Experience => "Experience", Page::More => "More", Page::About => "About", Page::SafetySupport => "Help & Safety", Page::AppInformation => "App Information", Page::Settings => "Settings", Page::DevicePreferences => "Device Preferences",
            },
        };
        let (heading, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::hover());
        ui.painter().text(heading.left_center(), Align2::LEFT_CENTER, title,
            FontId::new(32.0, egui::FontFamily::Name("bold".into())), style::colors(ui.ctx()).text);
        let status = match (self.options.offline, self.feed().loading, self.feed().errors.is_empty()) {
            (true, _, _) => "Offline",
            (_, true, _) => "Loading…",
            (_, _, false) => "Some data unavailable",
            _ => "",
        };
        if heading.width() > 520.0 {
            let status_rect = ui.painter().text(heading.right_center() - Vec2::new(8.0, 0.0),
                Align2::RIGHT_CENTER, status, FontId::proportional(12.0), style::colors(ui.ctx()).muted);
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
            FontId::new(22.0, egui::FontFamily::Name("bold".into())), style::colors(ui.ctx()).text);
        if see_all {
            let button = Rect::from_min_max(rect.right_top() - Vec2::new(88.0, 0.0), rect.right_bottom() - Vec2::new(8.0, 0.0));
            let response = ui.interact(button, ui.id().with(("see-all", title)), Sense::click());
            if response.hovered() {
                ui.painter().rect_filled(button, 6, style::colors(ui.ctx()).hover);
            }
            ui.painter().text(button.center(), Align2::CENTER_CENTER, "See All  ›", FontId::proportional(14.0), style::colors(ui.ctx()).text);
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
                        let response = game_card(ui, &game, self.feed().textures.get(&game.universe_id), self.feed().image_unavailable(game.universe_id), 170.0);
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
        if !self.feed().loading && self.feed().collections.is_empty() && self.search_query().is_empty() {
            ui.label(match self.options.offline { true => "You're offline.", false => "No experiences available." });
        }
        if let Some(error) = self.feed().errors.first().cloned() {
            ui.label(RichText::new(error).color(style::colors(ui.ctx()).muted));
            if ui.button("Retry").clicked() {
                if !self.options.offline && !self.search_requested.is_empty() {
                    self.search_feed.prepare_search();
                    self.search_feed.search(ui.ctx(), &self.search_requested, self.account.session.clone());
                    return;
                }
                self.refresh(ui.ctx());
            }
        }
        if self.feed().next.is_some() && self.collection.is_none()
            && ui.add_enabled(!self.feed().loading, egui::Button::new("Load more")).clicked() {
            self.feed_mut().more(ui.ctx());
        }
    }

    fn catalog_page(&mut self, ui: &mut egui::Ui, searching: bool) {
        if searching {
            ui.label(RichText::new(format!("Results for “{}”", self.search_query())).color(style::colors(ui.ctx()).muted));
            ui.add_space(12.0);
        }
        if !searching || self.options.offline {
            let genres = self.feed().games.iter().map(|game| game.genre.clone()).filter(|genre| !genre.is_empty()).collect::<std::collections::BTreeSet<_>>();
            ui.horizontal_wrapped(|ui| {
                for genre in std::iter::once("All".to_string()).chain(genres) {
                    if ui.add(egui::Button::new(&genre).selected(self.category == genre).corner_radius(20)).clicked() {
                        self.category = genre;
                    }
                }
            });
            ui.add_space(18.0);
        }
        let collection = (!searching).then_some(self.collection.as_ref()).flatten().and_then(|id| self.feed().collections.iter().find(|collection| collection.id == *id));
        if !searching && self.collection.is_some() && collection.is_none() && !self.feed().loading {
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
            (!self.options.offline && searching || game.matches(&self.search)) && (self.category == "All" || game.genre == self.category)
        }).collect::<Vec<_>>();
        if indices.is_empty() {
            if self.feed().loading { self.feed_controls(ui); return; }
            if !self.feed().errors.is_empty() { self.feed_controls(ui); return; }
            ui.add_space(64.0);
            ui.vertical_centered(|ui| {
                ui.label(bold("No experiences found", 24.0));
                ui.label(RichText::new("Try another name, creator, or category.").color(style::colors(ui.ctx()).muted));
                if ui.button("Clear search and filters").clicked() {
                    self.search.clear(); self.category = "All".into();
                    self.search_requested.clear(); self.search_dispatched.clear();
                    self.search_feed.prepare_search();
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
                let response = game_card(ui, game, self.feed().textures.get(&game.universe_id), self.feed().image_unavailable(game.universe_id), width);
                if ui.is_rect_visible(response.rect) { self.feed_mut().want_image(game.universe_id); }
                if response.clicked() { opened = Some(game.universe_id); }
                if (slot + 1) % columns == 0 { ui.end_row(); }
            }
        });
        if let Some(id) = opened { self.open_experience(ui.ctx(), id); }
    }

    fn show_dialog(&mut self, ctx: &egui::Context) {
        if self.dialog == Some(Dialog::LogOut) {
            let response = egui::Modal::new(egui::Id::new("logout-confirmation")).show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 80.0).clamp(240.0, 400.0));
                ui.label(bold("Log Out", 24.0));
                ui.add_space(12.0);
                ui.label("Are you sure you want to log out?");
                ui.add_space(20.0);
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() { self.dialog = None; }
                    if ui.button("Log Out").clicked() {
                        self.dialog = None;
                        self.account.sign_out(ctx);
                    }
                });
            });
            if response.should_close() { self.dialog = None; }
            return;
        }
        let Some(Dialog::Settings) = self.dialog else { return };
        let response = egui::Modal::new(egui::Id::new("client-dialog")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 80.0).clamp(240.0, 520.0));
            ui.label(bold("Settings", 24.0));
            ui.label(RichText::new(format!("rsblox {}", env!("CARGO_PKG_VERSION"))).color(style::colors(ui.ctx()).muted));
            ui.separator();
            ui.checkbox(&mut self.show_preview, "Show Connections");
            let account = self.account.session.as_ref().map(|session| session.display())
                .unwrap_or_else(|| "Not signed in".into());
            ui.label(RichText::new(account).color(style::colors(ui.ctx()).muted));
            if ui.button("Manage account").clicked() {
                self.dialog = None;
                self.account.open = true;
            }
            if let Some(error) = &self.account.error {
                ui.label(RichText::new(error).size(13.0).color(style::colors(ui.ctx()).muted));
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
            if let Some(status) = &self.log_status { ui.label(RichText::new(status).size(12.0).color(style::colors(ui.ctx()).muted)); }
            if self.options.offline {
                ui.label(RichText::new("Offline mode: network requests are disabled.").color(style::colors(ui.ctx()).muted));
            }
            for error in self.home.errors.iter().chain(&self.charts.errors) {
                ui.label(RichText::new(error).size(12.0).color(style::colors(ui.ctx()).muted));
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
            && (!(self.home.loading || self.charts.loading || self.home.pending_images > 0 || self.charts.pending_images > 0 || self.account.busy || self.connections.busy() || self.profile.busy() || self.public_avatar.loading || self.public_avatar.viewer.loading || self.details.busy() || self.avatar.loading || self.avatar.viewer.loading || self.avatar.pending_images > 0) || self.started.elapsed() > Duration::from_secs(25));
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
        if self.page == Page::PublicAvatar && let Some(state) = frame.wgpu_render_state() { self.public_avatar.viewer.install_gpu(state); }
        #[cfg(not(target_os = "android"))]
        if self.page == Page::ProfilePhoto && let Some(state) = frame.wgpu_render_state()
            && let Some(photo) = &mut self.profile_photo { photo.install_gpu(state); }
        self.render(ui);
        #[cfg(not(target_os = "android"))]
        if let Some(report) = &mut self.web_report {
            let visible = matches!(self.page, Page::Report | Page::Username | Page::Inventory | Page::Favorites) && !self.account.open && !self.search_suggestions.is_open() && self.dialog.is_none() && !egui::Popup::is_any_open(ui.ctx());
            report.update(frame, ui.ctx(), visible);
        }
        #[cfg(not(target_os = "android"))]
        web_report::pump();
        self.capture(ui.ctx());
    }
}

fn artwork(ui: &egui::Ui, rect: Rect, texture: Option<&egui::TextureHandle>, unavailable: bool) {
    if !ui.is_rect_visible(rect) { return; }
    if let Some(texture) = texture {
        egui::Image::new(texture).corner_radius(8).paint_at(ui, rect);
        return;
    }
    ui.painter().rect_filled(rect, 8, egui::Color32::from_rgba_unmultiplied(57, 59, 61, 128));
    if unavailable {
        style::icon_variant(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(48.0)), "image-unavailable", egui::Color32::from_rgb(101, 102, 104), true);
        return;
    }
    skeleton(ui, rect, 8);
}

fn skeleton(ui: &egui::Ui, rect: Rect, radius: u8) {
    if !ui.is_rect_visible(rect) { return; }
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
    let time = ui.input(|input| input.time as f32);
    if ui.ctx().global_style().animation_time == 0.0 {
        let pulse = (time * std::f32::consts::PI / 2.0).sin().powi(2);
        let alpha = ((0.12 + 0.1 * pulse) * 255.0).round() as u8;
        ui.painter().rect_filled(rect, radius, egui::Color32::from_rgba_unmultiplied(208, 217, 251, alpha));
        return;
    }
    let mut mesh = egui::Mesh::default();
    let radius = f32::from(radius).min(rect.width() / 2.0).min(rect.height() / 2.0);
    let offset = (time * 2.0).rem_euclid(3.0) - 1.5;
    let angle = 15.0_f32.to_radians();
    let columns = 64;
    let rows = 16;
    for column in 0..=columns {
        let x = rect.left() + rect.width() * column as f32 / columns as f32;
        let corner_distance = (radius - (x - rect.left()).min(rect.right() - x)).max(0.0);
        let inset = radius - (radius * radius - corner_distance * corner_distance).sqrt();
        for row in 0..=rows {
            let y = rect.top() + inset + (rect.height() - 2.0 * inset) * row as f32 / rows as f32;
            let position = Pos2::new(x, y);
            let normalized = position - rect.center();
            let gradient = (0.5 + angle.cos() * normalized.x / rect.width()
                + angle.sin() * normalized.y / rect.height() - offset).clamp(0.0, 1.0);
            let highlight = 1.0 - (gradient * 2.0 - 1.0).abs();
            let channel = |base: f32| (base + (255.0 - base) * highlight).round() as u8;
            let alpha = ((0.12 + 0.18 * highlight) * 255.0).round() as u8;
            mesh.colored_vertex(position, egui::Color32::from_rgba_unmultiplied(channel(208.0), channel(217.0), channel(251.0), alpha));
        }
        if column > 0 {
            for row in 0..rows {
                let current = column * (rows + 1) + row;
                let previous = current - (rows + 1);
                mesh.add_triangle(previous, previous + 1, current);
                mesh.add_triangle(current, previous + 1, current + 1);
            }
        }
    }
    ui.painter().add(egui::Shape::mesh(mesh));
}

fn game_card(ui: &mut egui::Ui, game: &Experience, texture: Option<&egui::TextureHandle>, unavailable: bool, width: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, width + 76.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), &game.name));
    let cover = Rect::from_min_size(rect.min, Vec2::splat(width));
    artwork(ui, cover, texture, unavailable);
    if response.hovered() || response.has_focus() {
        ui.painter().rect_stroke(cover.expand(2.0), 10, Stroke::new(2.0, style::colors(ui.ctx()).muted), egui::StrokeKind::Outside);
    }
    let painter = ui.painter().with_clip_rect(rect);
    let font = FontId::new(16.0, egui::FontFamily::Name("bold".into()));
    let mut job = egui::text::LayoutJob::simple(game.name.clone(), font, style::colors(ui.ctx()).text, width);
    job.wrap.max_rows = 2;
    job.wrap.break_anywhere = false;
    let galley = painter.layout_job(job);
    painter.galley(cover.left_bottom() + Vec2::new(0.0, 9.0), galley, style::colors(ui.ctx()).text);
    let baseline = rect.bottom() - 12.0;
    icon(&painter, Rect::from_center_size(Pos2::new(rect.left() + 7.0, baseline), Vec2::splat(14.0)), "like", style::colors(ui.ctx()).muted);
    let rating = game.rating.map(|rating| format!("{rating}%")).unwrap_or_else(|| "—".into());
    painter.text(Pos2::new(rect.left() + 19.0, baseline), Align2::LEFT_CENTER, rating, FontId::proportional(13.0), style::colors(ui.ctx()).muted);
    icon(&painter, Rect::from_center_size(Pos2::new(rect.left() + 76.0, baseline), Vec2::splat(14.0)), "avatar", style::colors(ui.ctx()).muted);
    let playing = game.playing.map(catalog::compact).unwrap_or_else(|| "—".into());
    painter.text(Pos2::new(rect.left() + 89.0, baseline), Align2::LEFT_CENTER, playing, FontId::proportional(13.0), style::colors(ui.ctx()).muted);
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
    #[test]
    fn explicit_session_env_is_not_read_in_offline_mode() {
        let ctx = egui::Context::default();
        let app = ClientApp::new(&ctx, LaunchOptions {
            offline: true, session_env: Some(PathBuf::from("missing-session-file.env")), ..Default::default()
        });
        assert!(!app.account.busy);
        assert!(!app.account.open);
        assert!(app.account.session.is_none());
    }

    #[cfg(not(target_os = "android"))]
    #[test]
    fn game_cards_expose_actual_names_and_button_roles_to_native_automation() {
        let ctx = egui::Context::default();
        style::install(&ctx);
        ctx.enable_accesskit();
        let game = catalog::test_experiences().remove(0);
        let mut output = ctx.run_ui(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(480.0, 1000.0))), ..Default::default()
        }, |ui| { game_card(ui, &game, None, true, 180.0); });
        output.textures_delta.clear();
        let tree = output.platform_output.accesskit_update.unwrap();
        let (_, card) = tree.nodes.iter().find(|(_, node)| node.label() == Some(game.name.as_str())).unwrap();
        assert_eq!(card.role(), egui::accesskit::Role::Button);
    }

    pub(super) fn frame(app: &mut ClientApp, ctx: &egui::Context, width: f32) -> egui::FullOutput {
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
    fn nested_profile_excursions_restore_games_and_public_avatar_in_back_order() {
        let ctx = egui::Context::default();
        let mut app = offline_app(&ctx);
        let back = |app: &mut ClientApp| {
            input_frame(app, &ctx, vec![egui::Event::Key {
                key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
            }]);
        };
        app.go(Page::Connections);
        app.open_profile(&ctx, 1);
        app.profile.open_social(connections_api::SocialList::Followers);
        let people_scroll = app.profile.scroll_id();
        app.open_profile(&ctx, 156);
        let profile_scroll = app.profile.scroll_id();
        let game = app.home.games[0].universe_id;
        app.open_experience(&ctx, game);
        let detail_scroll = app.details.scroll_id();
        app.open_profile(&ctx, 7);
        let child_scroll = app.profile.scroll_id();
        app.open_experience(&ctx, game);
        let child_detail_scroll = app.details.scroll_id();
        assert_ne!(detail_scroll, child_detail_scroll);
        app.open_profile(&ctx, 8);
        app.public_avatar.preview_user(&ctx, 8);
        app.go(Page::PublicAvatar);
        app.open_profile(&ctx, 9);
        app.public_avatar.preview_user(&ctx, 9);
        assert_eq!(app.profile_excursions.len(), 3);
        #[cfg(not(target_os = "android"))]
        for destination in [Page::Inventory, Page::Favorites] {
            app.go(destination);
            assert_eq!(app.profile_excursions.len(), 3);
            app.close_report(&ctx);
            assert!(app.page == Page::Profile);
            assert_eq!(app.profile.user_id(), Some(9));
        }
        app.go(Page::ProfileQr);
        app.profile_qr = Some(profile_qr::ProfileQr::default());
        assert_eq!(app.profile_excursions.len(), 3);
        back(&mut app);
        assert!(app.page == Page::Profile && app.profile_qr.is_none());
        assert_eq!(app.profile_excursions.len(), 3);
        back(&mut app);
        assert!(app.page == Page::PublicAvatar);
        assert_eq!(app.public_avatar.user_id, Some(8));
        assert_eq!(app.profile.user_id(), Some(8));
        back(&mut app);
        assert!(app.page == Page::Profile);
        back(&mut app);
        assert!(app.page == Page::Experience);
        assert_eq!(app.details.scroll_id(), child_detail_scroll);
        assert_eq!(app.profile.scroll_id(), child_scroll);
        back(&mut app);
        assert!(app.page == Page::Profile);
        back(&mut app);
        assert!(app.page == Page::Experience);
        assert_eq!(app.details.scroll_id(), detail_scroll);
        assert_eq!(app.profile.scroll_id(), profile_scroll);
        back(&mut app);
        back(&mut app);
        assert_eq!(app.profile.scroll_id(), people_scroll);
        back(&mut app);
        back(&mut app);
        assert!(app.page == Page::Connections);
        assert!(app.profile_excursions.is_empty());
        app.open_profile(&ctx, 1);
        app.go(Page::Avatar);
        app.avatar_from_profile = true;
        app.avatar.user_id = Some(7);
        app.open_profile(&ctx, 156);
        app.go(Page::ProfileQr);
        app.profile_qr = Some(profile_qr::ProfileQr::default());
        back(&mut app);
        assert!(app.page == Page::Profile && app.profile_qr.is_none());
        back(&mut app);
        assert!(app.page == Page::Avatar && app.avatar_from_profile);
        assert_eq!(app.avatar.user_id, Some(7));
        back(&mut app);
        assert!(app.page == Page::Profile);
        assert_eq!(app.profile.user_id(), Some(1));
        app.open_experience(&ctx, game);
        app.open_profile(&ctx, 7);
        app.go(Page::Home);
        assert!(app.profile_excursions.is_empty());
    }

    #[test]
    fn game_art_distinguishes_loading_from_failure_without_false_error_text() {
        let ctx = egui::Context::default();
        style::install(&ctx);
        for unavailable in [false, true] {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                artwork(ui, Rect::from_min_size(Pos2::ZERO, Vec2::splat(170.0)), None, unavailable);
            });
            output.textures_delta.clear();
            assert!(!texts(&output).contains("Image unavailable"));
            let glyphs = output.shapes.iter().filter(|shape| matches!(&shape.shape, egui::Shape::Text(_))).count();
            assert_eq!(glyphs, usize::from(unavailable));
            assert_eq!(output.shapes.iter().any(|shape| matches!(shape.shape, egui::Shape::Mesh(_))), !unavailable);
        }
    }

    #[test]
    fn game_art_uses_gradient_or_reduced_motion_pulse() {
        let ctx = egui::Context::default();
        style::install(&ctx);
        let input = egui::RawInput { time: Some(0.75), ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| artwork(ui, Rect::from_min_size(Pos2::ZERO, Vec2::splat(170.0)), None, false));
        let mesh = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Mesh(mesh) => Some(mesh),
            _ => None,
        }).unwrap();
        assert!(mesh.vertices.iter().any(|vertex| vertex.color != mesh.vertices[0].color));
        assert!(mesh.is_valid());
        output.textures_delta.clear();
        let mut style = (*ctx.global_style()).clone();
        style.animation_time = 0.0;
        ctx.set_global_style(style);
        let input = egui::RawInput { time: Some(1.0), ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| artwork(ui, Rect::from_min_size(Pos2::ZERO, Vec2::splat(170.0)), None, false));
        assert!(!output.shapes.iter().any(|shape| matches!(shape.shape, egui::Shape::Mesh(_))));
        assert_eq!(output.shapes.iter().filter(|shape| matches!(shape.shape, egui::Shape::Rect(_))).count(), 2);
        output.textures_delta.clear();
    }

    #[test]
    fn policy_gift_cards_tile_opens_external_link_with_source() {
        for (source, expected) in [("", format!("https://www.roblox.com/giftcards?ref={}-more-page", std::env::consts::OS)),
            ("partner&campaign", "https://www.roblox.com/giftcards?ref=partner%26campaign-more-page".into())] {
            let ctx = egui::Context::default();
            let mut app = offline_app(&ctx);
            let policy = serde_json::json!({
                "MorePageContent": {"Navigation": ["GiftCards"], "Action": []},
                "GiftCardSourceRefOverride": source,
            });
            app.more.use_policy_json(&policy.to_string());
            app.go(Page::More);
            let output = frame(&mut app, &ctx, 1440.0);
            let position = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "Gift Cards" => Some(text.pos + text.galley.size() * 0.5),
                _ => None,
            }).unwrap();
            let pointer = |pressed| vec![egui::Event::PointerMoved(position), egui::Event::PointerButton {
                pos: position, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
            }];
            input_frame(&mut app, &ctx, pointer(true));
            let output = input_frame(&mut app, &ctx, pointer(false));
            assert!(output.platform_output.commands.contains(&egui::OutputCommand::OpenUrl(egui::OpenUrl::new_tab(expected.clone()))));
            let output = input_frame(&mut app, &ctx, vec![egui::Event::Key {
                key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
            }]);
            assert!(output.platform_output.commands.contains(&egui::OutputCommand::OpenUrl(egui::OpenUrl::new_tab(expected.clone()))));
            assert_eq!(app.page, Page::More);
        }
    }

    #[test]
    fn terms_tile_opens_policy_link_or_default_with_pointer_and_keyboard() {
        for (policy, expected) in [
            (r#"{}"#, "https://www.roblox.com/info/terms"),
            (r#"{"TermsOfUseLink":""}"#, "https://www.roblox.com/info/terms"),
            (r#"{"TermsOfUseLink":"file:///tmp/terms"}"#, "https://www.roblox.com/info/terms"),
            (r#"{"TermsOfUseLink":"https://example.com/legal/terms"}"#, "https://example.com/legal/terms"),
        ] {
            let ctx = egui::Context::default();
            let mut app = offline_app(&ctx);
            app.more.use_policy_json(policy);
            app.go(Page::More);
            let output = frame(&mut app, &ctx, 1440.0);
            let position = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "Terms" => Some(text.pos + text.galley.size() * 0.5),
                _ => None,
            }).unwrap();
            let pointer = |pressed| vec![egui::Event::PointerMoved(position), egui::Event::PointerButton {
                pos: position, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
            }];
            input_frame(&mut app, &ctx, pointer(true));
            let output = input_frame(&mut app, &ctx, pointer(false));
            assert!(output.platform_output.commands.contains(&egui::OutputCommand::OpenUrl(egui::OpenUrl::new_tab(expected))));
            let output = input_frame(&mut app, &ctx, vec![egui::Event::Key {
                key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
            }]);
            assert!(output.platform_output.commands.contains(&egui::OutputCommand::OpenUrl(egui::OpenUrl::new_tab(expected))));
            assert_eq!(app.page, Page::More);
        }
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
        let output = frame(&mut app, &ctx, 1440.0);
        let position = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "Create" => Some(text.pos + text.galley.size() * 0.5),
            _ => None,
        }).unwrap();
        let event = |pressed| vec![egui::Event::PointerMoved(position), egui::Event::PointerButton {
            pos: position, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        }];
        input_frame(&mut app, &ctx, event(true));
        let output = input_frame(&mut app, &ctx, event(false));
        let target = format!("https://create.roblox.com/?utm_content=more_page&utm_source=UAP&utm_app_version={}&utm_app_id=unknown&utm_btid=0", env!("CARGO_PKG_VERSION"));
        assert!(output.platform_output.commands.contains(&egui::OutputCommand::OpenUrl(egui::OpenUrl::new_tab(target.clone()))));
        let output = input_frame(&mut app, &ctx, vec![egui::Event::Key {
            key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
        }]);
        assert!(output.platform_output.commands.contains(&egui::OutputCommand::OpenUrl(egui::OpenUrl::new_tab(target))));
        input_frame(&mut app, &ctx, vec![egui::Event::Key {
            key: egui::Key::Enter, physical_key: None, pressed: false, repeat: false, modifiers: egui::Modifiers::NONE,
        }]);
        assert_eq!(app.page, Page::More);
        click_text(&mut app, &ctx, "Connections");
        assert_eq!(app.page, Page::Connections);
        click_text(&mut app, &ctx, "More");
        click_text(&mut app, &ctx, "Settings");
        assert_eq!(app.page, Page::Settings);
        assert!(app.dialog.is_none());
    }

    #[test]
    fn help_and_safety_uses_original_legacy_rows_and_help_url() {
        for (width, left) in [(1440.0, 240.0), (800.0, 124.0)] {
            let ctx = egui::Context::default();
            let mut app = offline_app(&ctx);
            app.more.use_reference_policy();
            app.go(Page::More);
            frame(&mut app, &ctx, 1440.0);
            click_text(&mut app, &ctx, "Help & Safety");
            assert_eq!(app.page, Page::SafetySupport);
            let output = frame(&mut app, &ctx, width);
            for (index, label) in ["Help", "Report and Appeals"].into_iter().enumerate() {
                let text = output.shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.text() == label => Some(text),
                    _ => None,
                }).unwrap();
                assert!((text.pos.x - left - 20.0).abs() < 0.1);
                assert!((text.pos.y + text.galley.size().y / 2.0 - (128.5 + index as f32 * 50.0 + match index == 1 { true => 0.5, false => 0.0 })).abs() < 0.1);
            }
            assert!(!texts(&output).contains("Search experiences"));
            let output = frame(&mut app, &ctx, 1440.0);
            let position = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "Help" => Some(text.pos + text.galley.size() / 2.0),
                _ => None,
            }).unwrap();
            for pressed in [true, false] {
                let output = input_frame(&mut app, &ctx, vec![egui::Event::PointerMoved(position), egui::Event::PointerButton {
                    pos: position, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
                }]);
                if !pressed {
                    assert!(output.platform_output.commands.contains(&egui::OutputCommand::OpenUrl(egui::OpenUrl::new_tab("https://www.roblox.com/help"))));
                }
            }
            let output = input_frame(&mut app, &ctx, vec![egui::Event::Key {
                key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
            }]);
            assert!(output.platform_output.commands.contains(&egui::OutputCommand::OpenUrl(egui::OpenUrl::new_tab("https://www.roblox.com/help"))));
            input_frame(&mut app, &ctx, vec![egui::Event::Key {
                key: egui::Key::Enter, physical_key: None, pressed: false, repeat: false, modifiers: egui::Modifiers::NONE,
            }]);
            click_text(&mut app, &ctx, "Report and Appeals");
            assert_eq!(app.page, Page::SafetySupport);
            input_frame(&mut app, &ctx, vec![egui::Event::Key {
                key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
            }]);
            assert_eq!(app.page, Page::More);
        }
    }

    #[test]
    fn navigation_headshot_loading_stays_inside_the_original_circle() {
        let ctx = egui::Context::default();
        style::install(&ctx);
        let portrait = Rect::from_min_size(Pos2::new(100.0, 100.0), Vec2::splat(36.0));
        let mut output = ctx.run_ui(egui::RawInput { time: Some(0.75), ..Default::default() }, |ui| skeleton(ui, portrait, 18));
        output.textures_delta.clear();
        let mesh = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Mesh(mesh) => Some(mesh),
            _ => None,
        }).unwrap();
        assert_eq!(mesh.vertices.len(), 65 * 17);
        for vertex in &mesh.vertices {
            assert!(vertex.pos.distance_sq(portrait.center()) <= 18.0_f32.powi(2) + 0.01);
        }
        let mut app = offline_app(&ctx);
        let output = frame(&mut app, &ctx, 1440.0);
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Circle(circle) if circle.radius == 18.0 && circle.fill == egui::Color32::from_rgb(57, 59, 61))));
        click_text(&mut app, &ctx, "Avatar");
        assert_eq!(app.page, Page::Avatar);
    }

    #[test]
    fn logout_confirmation_cancel_and_escape_do_not_sign_out() {
        let ctx = egui::Context::default();
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/account", listener.local_addr().unwrap());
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
        let session = account::RobloxSession::validate_at("local-test-session", &url).unwrap();
        server.join().unwrap();
        let mut app = offline_app(&ctx);
        app.go(Page::More);
        app.account.session = Some(session.clone());
        app.account.status = "Still signed in".into();
        frame(&mut app, &ctx, 1440.0);
        let (portrait_tx, portrait_rx) = mpsc::channel();
        app.navigation_headshot_rx = Some(portrait_rx);
        portrait_tx.send(Some(egui::ColorImage::filled([48, 48], egui::Color32::RED))).unwrap();
        app.poll(&ctx);
        let portrait_id = app.navigation_headshot.as_ref().unwrap().id();
        click_text(&mut app, &ctx, "Log Out");
        assert_eq!(app.dialog, Some(Dialog::LogOut));
        assert!(std::sync::Arc::ptr_eq(app.account.session.as_ref().unwrap(), &session));
        frame(&mut app, &ctx, 1440.0);
        let output = frame(&mut app, &ctx, 1440.0);
        assert!(texts(&output).contains("Are you sure you want to log out?"));
        click_text(&mut app, &ctx, "Cancel");
        assert!(app.dialog.is_none());
        assert_eq!(app.account.status, "Still signed in");
        assert!(std::sync::Arc::ptr_eq(app.account.session.as_ref().unwrap(), &session));
        assert_eq!(app.page, Page::More);
        app.dialog = Some(Dialog::LogOut);
        input_frame(&mut app, &ctx, vec![egui::Event::Key {
            key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
        }]);
        assert!(app.dialog.is_none());
        assert_eq!(app.account.status, "Still signed in");
        assert!(std::sync::Arc::ptr_eq(app.account.session.as_ref().unwrap(), &session));
        assert_eq!(app.page, Page::More);
        assert_eq!(app.navigation_headshot.as_ref().unwrap().id(), portrait_id);
        let (late_tx, late_rx) = mpsc::channel();
        app.navigation_headshot_rx = Some(late_rx);
        app.account.session = None;
        app.poll(&ctx);
        assert!(app.navigation_headshot.is_none());
        assert!(app.navigation_headshot_rx.is_none());
        assert!(app.navigation_user.is_none());
        assert!(late_tx.send(Some(egui::ColorImage::filled([48, 48], egui::Color32::BLUE))).is_err());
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
    fn online_search_keeps_the_draft_separate_until_enter_confirms_it() {
        let ctx = egui::Context::default();
        let mut app = offline_app(&ctx);
        app.options.offline = false;
        let top_bar = |app: &mut ClientApp, events| {
            let mut output = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 1000.0))),
                events, ..Default::default()
            }, |ui| app.top_bar(ui));
            output.textures_delta.clear();
        };
        top_bar(&mut app, Vec::new());
        top_bar(&mut app, vec![egui::Event::Key {
            key: egui::Key::K, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::CTRL,
        }]);
        top_bar(&mut app, vec![egui::Event::Text("blox fruits".into())]);
        assert_eq!(app.search, "blox fruits");
        assert!(app.search_requested.is_empty());
        assert!(std::ptr::eq(app.feed(), &app.home));
        top_bar(&mut app, vec![egui::Event::Key {
            key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
        }]);
        assert_eq!(app.search_requested, "blox fruits");
        assert_eq!(app.page, Page::All);
        assert!(std::ptr::eq(app.feed(), &app.search_feed));
        app.search = "an unsubmitted edit".into();
        assert_eq!(app.search_query(), "blox fruits");
        app.search_dispatched.clone_from(&app.search_requested);
        input_frame(&mut app, &ctx, vec![egui::Event::Key {
            key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
        }]);
        assert_eq!(app.search, "blox fruits");
        assert_eq!(app.search_requested, "blox fruits");
        app.go(Page::Home);
        assert!(app.search_query().is_empty());
    }

    #[test]
    fn global_search_uses_server_order_instead_of_filtering_loaded_collections() {
        let ctx = egui::Context::default();
        let mut app = offline_app(&ctx);
        app.options.offline = false;
        app.search = "blox fruits".into();
        app.search_requested = app.search.clone();
        app.search_dispatched = app.search.clone();
        app.collection = Some("old-collection".into());
        app.search_feed.games = vec![catalog::test_experiences()[3].clone(), catalog::test_experiences()[1].clone()];
        let output = frame(&mut app, &ctx, 1440.0);
        let text = texts(&output);
        assert!(text.find("RIVALS").unwrap() < text.find("Blox Fruits").unwrap());
        assert!(!text.contains("This collection is no longer available"));
        assert!(!text.lines().any(|line| line == "All"));
        click_text(&mut app, &ctx, "RIVALS");
        assert_eq!(app.page, Page::Experience);
        assert_eq!(app.details.game.as_ref().unwrap().universe_id, 6035872082);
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

    pub(super) fn click_text(app: &mut ClientApp, ctx: &egui::Context, label: &str) {
        let output = frame(app, ctx, 1440.0);
        let position = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == label || (label == "More actions" && text.pos.x > 64.0 && matches!(text.galley.text(), "\u{f131}" | "\u{ea95}")) => Some(text.pos + text.galley.size() * 0.5),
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
    fn disabled_qr_policy_blocks_link_generation_and_logout_restores_login() {
        let ctx = egui::Context::default();
        let mut app = offline_app(&ctx);
        let session = profile::tests::test_session();
        app.more = more::More::new(false);
        app.account.session = Some(session.clone());
        app.more.sync_session(Some(session));
        app.more.use_policy_json(r#"{"EnableProfileQrCode":false}"#);
        app.go(Page::ProfileQr);
        app.profile_qr = Some(profile_qr::ProfileQr::default());
        let text = texts(&frame(&mut app, &ctx, 700.0));
        assert!(text.contains("QR code is unavailable."));
        assert!(!text.contains("Scan to view my profile."));
        app.account.session = None;
        assert!(texts(&frame(&mut app, &ctx, 700.0)).contains("Log in to view your QR code."));
        click_text(&mut app, &ctx, "‹ Back");
        assert_eq!(app.page, Page::Profile);
        assert!(app.profile_qr.is_none());
    }

    #[test]
    fn qr_back_and_other_destinations_keep_the_underlying_profile_route() {
        let ctx = egui::Context::default();
        let mut app = offline_app(&ctx);
        app.open_profile(&ctx, 1);
        let scroll = app.profile.scroll_id();
        app.go(Page::ProfileQr);
        app.profile_qr = Some(profile_qr::ProfileQr::default());
        assert!(texts(&frame(&mut app, &ctx, 700.0)).contains("Log in to view your QR code."));
        click_text(&mut app, &ctx, "‹ Back");
        assert_eq!(app.page, Page::Profile);
        assert!(app.profile_qr.is_none());
        assert_eq!(app.profile.scroll_id(), scroll);
        app.go(Page::ProfileQr);
        app.profile_qr = Some(profile_qr::ProfileQr::default());
        app.open_experience(&ctx, 994732206);
        assert_eq!(app.detail_return, Page::Profile);
        assert!(app.profile_qr.is_none());
        input_frame(&mut app, &ctx, vec![egui::Event::Key {
            key: egui::Key::Escape, physical_key: None, pressed: true,
            repeat: false, modifiers: egui::Modifiers::NONE,
        }]);
        assert_eq!(app.page, Page::Profile);
        assert_eq!(app.profile.scroll_id(), scroll);
        app.go(Page::ProfileQr);
        app.profile_qr = Some(profile_qr::ProfileQr::default());
        app.open_profile(&ctx, 1);
        assert_ne!(app.profile_return, Page::ProfileQr);
        assert!(app.profile_qr.is_none());
    }

    #[test]
    fn profile_routes_keep_the_connections_origin_and_game_detail_return() {
        let ctx = egui::Context::default();
        let mut app = offline_app(&ctx);
        app.go(Page::Connections);
        app.connections.profile_request = Some(1);
        frame(&mut app, &ctx, 1440.0);
        assert_eq!(app.page, Page::Profile);
        assert_eq!(app.profile_return, Page::Connections);
        app.open_profile(&ctx, 156);
        assert_eq!(app.profile_return, Page::Connections);
        let previous_profile_scroll = app.profile.scroll_id();
        app.open_profile(&ctx, 156);
        assert_ne!(app.profile.scroll_id(), previous_profile_scroll);
        assert_eq!(app.profile_history.len(), 1);
        app.open_experience(&ctx, 1686885941);
        assert_eq!(app.detail_return, Page::Profile);
        click_text(&mut app, &ctx, "‹  Back");
        assert_eq!(app.page, Page::Profile);
        click_text(&mut app, &ctx, "‹ Back");
        assert_eq!(app.page, Page::Profile);
        assert_eq!(app.profile.user_id(), Some(1));
        click_text(&mut app, &ctx, "‹ Back");
        assert_eq!(app.page, Page::Connections);
        app.avatar.preview_user(&ctx, 42);
        app.public_avatar.preview_user(&ctx, 1);
        app.go(Page::PublicAvatar);
        click_text(&mut app, &ctx, "‹ Back");
        assert_eq!(app.page, Page::Profile);
        assert_eq!(app.avatar.user_id, Some(42));
        assert_eq!(app.public_avatar.user_id, Some(1));
        app.go(Page::Avatar);
        app.avatar_from_profile = true;
        click_text(&mut app, &ctx, "‹ Back");
        assert_eq!(app.page, Page::Profile);
        assert_eq!(app.avatar.user_id, Some(42));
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

    #[test]
    fn color_mode_dropdown_changes_real_routes_and_escape_closes_only_the_menu() {
        let ctx = egui::Context::default();
        let mut app = offline_app(&ctx);
        app.more.use_reference_policy();
        app.go(Page::DevicePreferences);
        let output = frame(&mut app, &ctx, 1440.0);
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Rect(rect) if rect.rect.size() == Vec2::new(310.0, 48.0))));
        click_text(&mut app, &ctx, "Dark");
        let output = frame(&mut app, &ctx, 1440.0);
        assert!(texts(&output).contains("System") && texts(&output).contains("Light"));
        input_frame(&mut app, &ctx, vec![egui::Event::Key {
            key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
        }]);
        assert_eq!(app.page, Page::DevicePreferences);
        assert!(!egui::Popup::is_any_open(&ctx));
        input_frame(&mut app, &ctx, vec![egui::Event::Key {
            key: egui::Key::Escape, physical_key: None, pressed: false, repeat: false, modifiers: egui::Modifiers::NONE,
        }]);
        click_text(&mut app, &ctx, "Dark");
        click_text(&mut app, &ctx, "Light");
        assert_eq!(app.preferences.color_mode(), settings::ColorMode::Light);
        assert_eq!(ctx.theme(), egui::Theme::Light);
        for (page, label, expected) in [
            (Page::Home, "Home", egui::Color32::from_rgb(32, 34, 39)),
            (Page::Charts, "Charts", egui::Color32::from_rgb(32, 34, 39)),
            (Page::Settings, "Account Info", egui::Color32::from_rgb(73, 77, 90)),
            (Page::About, "App Information", egui::Color32::from_rgb(73, 77, 90)),
            (Page::AppInformation, "Licensing", egui::Color32::from_rgb(32, 34, 39)),
            (Page::DevicePreferences, "Reduce motion", egui::Color32::from_rgb(73, 77, 90)),
        ] {
            app.go(page);
            for width in [1440.0, 700.0, 480.0] {
                frame(&mut app, &ctx, width);
                let output = frame(&mut app, &ctx, width);
                let label = output.shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.text() == label && text.pos.x > 64.0 => Some(text),
                    _ => None,
                }).unwrap();
                assert_eq!(label.galley.job.sections[0].format.color, expected);
                assert!(label.pos.x + label.galley.size().x <= width, "{page:?} overflows at {width}");
                assert_eq!(ctx.global_style().visuals.panel_fill, egui::Color32::WHITE);
            }
        }
        app.go(Page::DevicePreferences);
        click_text(&mut app, &ctx, "Light");
        click_text(&mut app, &ctx, "Dark");
        assert_eq!(ctx.theme(), egui::Theme::Dark);
        assert_eq!(ctx.global_style().visuals.panel_fill, style::BACKGROUND);
        assert!(!app.preferences.reduced_motion);
    }

    #[test]
    fn launch_theme_applies_once_and_selected_controls_keep_emphasis_foreground() {
        let ctx = egui::Context::default();
        style::install(&ctx);
        let mut app = ClientApp::new(&ctx, LaunchOptions { offline: true, device_preferences: true,
            theme: Some(egui::ThemePreference::Light), ..Default::default() });
        frame(&mut app, &ctx, 1440.0);
        assert_eq!(app.page, Page::DevicePreferences);
        assert_eq!(app.preferences.color_mode(), settings::ColorMode::Light);
        assert!(app.options.theme.is_none());
        app.go(Page::Avatar);
        let output = frame(&mut app, &ctx, 700.0);
        let selected = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "3D" => Some(text),
            _ => None,
        }).unwrap();
        assert_eq!(selected.galley.job.sections[0].format.color, egui::Color32::PLACEHOLDER);
        assert_eq!(selected.fallback_color, TEXT);
        let output = frame(&mut app, &ctx, 1440.0);
        let active_tab = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "Customize" => Some(text),
            _ => None,
        }).unwrap();
        assert_eq!(active_tab.galley.job.sections[0].format.color, style::colors(&ctx).text);
        app.go(Page::DevicePreferences);
        click_text(&mut app, &ctx, "Light");
        for key in [egui::Key::ArrowDown, egui::Key::ArrowDown, egui::Key::Enter] {
            input_frame(&mut app, &ctx, vec![egui::Event::Key {
                key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
            }]);
            input_frame(&mut app, &ctx, vec![egui::Event::Key {
                key, physical_key: None, pressed: false, repeat: false, modifiers: egui::Modifiers::NONE,
            }]);
        }
        assert_eq!(app.preferences.color_mode(), settings::ColorMode::Dark);
        assert!(!egui::Popup::is_any_open(&ctx));
        frame(&mut app, &ctx, 1440.0);
        assert_eq!(ctx.theme(), egui::Theme::Dark);
    }
}
