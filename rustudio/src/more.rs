use std::sync::{Arc, mpsc};
use egui::{FontId, Pos2, Rect, RichText, Sense, Vec2};
use serde::Deserialize;
use crate::account::{Result, RobloxSession};
use crate::{avatar_api::public_json, style};

const POLICY_URL: &str = "https://apis.roblox.com/guac-v2/v1/bundles/app-policy";

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub(crate) enum Item {
    Catalog, Profile, Friends, Groups, Inventory, Messages, CreateGames, Blog, Learn, GiftCards,
    Settings, About, SafetySupport,
    #[serde(alias = "Login Code")]
    LoginCode,
    #[serde(rename = "About_Terms")]
    Terms,
    LogOut,
    #[serde(other)]
    Unknown,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Menu {
    navigation: Vec<Item>,
    action: Vec<Item>,
}

impl Default for Menu {
    fn default() -> Self {
        // Original deferred #15940: the no-policy menu, not a list of every item definition.
        Self { navigation: vec![Item::Terms], action: vec![Item::LogOut] }
    }
}

#[derive(Deserialize)]
enum AboutPageType {
    About,
    #[serde(other)]
    Unknown,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Policy {
    more_page_content: Option<Menu>,
    about_page_type: Option<AboutPageType>,
    settings_page_type: Option<crate::settings::PageType>,
    enable_profile_qr_code: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_terms_url")]
    terms_of_use_link: Option<url::Url>,
    gift_card_source_ref_override: Option<String>,
    enable_notification_preferences_page: Option<bool>,
    #[serde(rename = "renamePaymentsToSpendingTab")]
    rename_payments_to_spending_tab: Option<bool>,
    #[serde(rename = "renameFriendsToConnections")]
    rename_friends: Option<bool>,
}

fn deserialize_terms_url<'de, D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Option<url::Url>, D::Error> {
    let link = Option::<String>::deserialize(deserializer)?;
    Ok(link.and_then(|link| url::Url::parse(&link).ok()).filter(|link| link.scheme() == "https"))
}

// Deferred #16007 and UIBlox GridMetrics #4145, wide non-directional branch.
#[derive(Debug)]
struct Grid {
    padding: f32,
    columns: usize,
    cell: f32,
}
impl Grid {
    fn new(width: f32) -> Self {
        let padding = match width > 1020.0 { true => (width - 924.0) / 2.0, false => 48.0 };
        let available = width - 2.0 * padding;
        let columns = ((available + 24.0) / (160.0 + 24.0)).floor().max(2.0) as usize;
        let cell = ((available - (columns - 1) as f32 * 24.0) / columns as f32).floor();
        Self { padding, columns, cell }
    }
}

pub(crate) struct More {
    offline: bool,
    session: Option<Arc<RobloxSession>>,
    generation: u64,
    requested: bool,
    loading: bool,
    policy: Option<Policy>,
    error: Option<String>,
    tx: mpsc::Sender<(u64, Result<Policy>)>,
    rx: mpsc::Receiver<(u64, Result<Policy>)>,
}

impl More {
    pub fn new(offline: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        Self { offline, session: None, generation: 0, requested: false, loading: false,
            policy: None, error: None, tx, rx }
    }

    pub fn sync_session(&mut self, session: Option<Arc<RobloxSession>>) {
        if self.session.as_ref().map(Arc::as_ptr) == session.as_ref().map(Arc::as_ptr) { return }
        self.session = session;
        self.generation += 1;
        self.policy = None;
        self.error = None;
        self.requested = false;
        self.loading = false;
    }

    fn request(&mut self, ctx: &egui::Context) {
        self.generation += 1;
        self.requested = true;
        self.loading = true;
        self.error = None;
        let (session, generation, tx, ctx) = (self.session.clone(), self.generation, self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = match session {
                Some(session) => session.get(POLICY_URL),
                None => public_json(POLICY_URL),
            };
            let _ = tx.send((generation, result));
            ctx.request_repaint();
        });
    }

    #[cfg(test)]
    pub fn use_reference_policy(&mut self) {
        self.policy = Some(crate::diagnostics::json(include_bytes!("../tests/fixtures/app-policy-guest.json"), POLICY_URL).unwrap());
    }

    #[cfg(test)]
    pub fn use_policy_json(&mut self, policy: &str) {
        self.policy = Some(serde_json::from_str(policy).unwrap());
        self.requested = true;
    }

    pub fn terms_url(&self) -> &str {
        self.policy.as_ref().and_then(|policy| policy.terms_of_use_link.as_ref())
            .map(url::Url::as_str).unwrap_or("https://www.roblox.com/info/terms")
    }

    pub fn gift_cards_url(&self) -> url::Url {
        let source = self.policy.as_ref().and_then(|policy| policy.gift_card_source_ref_override.as_deref())
            .filter(|source| !source.is_empty()).unwrap_or(std::env::consts::OS);
        url::Url::parse_with_params("https://www.roblox.com/giftcards", &[("ref", format!("{source}-more-page"))]).unwrap()
    }

    pub fn about_available(&self) -> bool {
        matches!(self.policy.as_ref().and_then(|policy| policy.about_page_type.as_ref()), Some(AboutPageType::About))
    }

    pub fn settings_menu(&self) -> Option<crate::settings::Menu> {
        let policy = self.policy.as_ref()?;
        let page_type = policy.settings_page_type.unwrap_or_default();
        if page_type == crate::settings::PageType::Unknown { return None; }
        Some(crate::settings::Menu { page_type, enable_notifications: policy.enable_notification_preferences_page.unwrap_or(false),
            rename_billing: policy.rename_payments_to_spending_tab.unwrap_or(false), ..Default::default() })
    }
    pub fn profile_qr_enabled(&self) -> bool {
        self.policy.as_ref().and_then(|policy| policy.enable_profile_qr_code).unwrap_or(false)
    }
    pub fn poll(&mut self) {
        while let Ok((generation, result)) = self.rx.try_recv() {
            if generation != self.generation { continue }
            self.loading = false;
            match result {
                Ok(policy) => self.policy = Some(policy),
                Err(error) => self.error = Some(error),
            }
        }
    }

    pub fn show_status(&mut self, ui: &mut egui::Ui, padding: f32) -> bool {
        if !self.offline && !self.requested { self.request(ui.ctx()); }
        if !self.loading && !self.offline && self.error.is_none() { return false; }
        ui.horizontal(|ui| {
            ui.add_space(padding);
            if self.loading { ui.spinner(); ui.label("Loading…"); }
            if self.offline { ui.label(RichText::new("Offline").color(style::colors(ui.ctx()).muted)); }
            if let Some(error) = &self.error {
                ui.label(error);
                if ui.button("Retry").clicked() { self.request(ui.ctx()); }
            }
        });
        ui.add_space(24.0);
        true
    }

    pub fn show(&mut self, ui: &mut egui::Ui) -> Option<Item> {
        let grid = Grid::new(ui.available_width());
        ui.add_space(24.0);
        let mut chosen = None;
        self.show_status(ui, grid.padding);
        let fallback = Menu::default();
        let menu = self.policy.as_ref().and_then(|policy| policy.more_page_content.as_ref()).unwrap_or(&fallback);
        // #15924 rejects unknown definitions. Experiment-gated definitions remain unmapped.
        let items = menu.navigation.iter().copied().filter(|item| !matches!(item, Item::Unknown | Item::LogOut)).collect::<Vec<_>>();
        let rename = self.policy.as_ref().and_then(|policy| policy.rename_friends).unwrap_or(false);
        let grid_width = grid.columns as f32 * grid.cell + (grid.columns - 1) as f32 * 24.0;
        for row in items.chunks(grid.columns) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 24.0;
                // UIGridLayout centers the entire grid, including floor-rounding remainder.
                ui.add_space((ui.available_width() - grid_width) / 2.0);
                for item in row {
                    let enabled = matches!(item, Item::Friends | Item::Terms | Item::CreateGames | Item::SafetySupport | Item::GiftCards) || (*item == Item::About && self.about_available()) || (*item == Item::Settings && self.settings_menu().is_some());
                    ui.add_enabled_ui(enabled, |ui| {
                        let response = self.tile(ui, *item, rename, grid.cell);
                        if response.clicked() {
                            response.request_focus();
                            chosen = Some(*item);
                        }
                    });
                }
            });
            ui.add_space(24.0 - ui.spacing().item_spacing.y);
        }
        if items.is_empty() {
            ui.horizontal(|ui| { ui.add_space(grid.padding); ui.label("No items to display."); });
            ui.add_space(24.0);
        }
        if menu.action.contains(&Item::LogOut) {
            ui.horizontal(|ui| {
                let width = (ui.available_width() - grid.padding * 2.0).min(640.0);
                ui.add_space((ui.available_width() - width) / 2.0);
                if ui.add_enabled(self.session.is_some(), egui::Button::new(style::bold("Log Out", 20.0))
                    .min_size(Vec2::new(width, 48.0))).clicked() { chosen = Some(Item::LogOut); }
            });
        }
        ui.add_space(24.0);
        chosen
    }

    fn tile(&self, ui: &mut egui::Ui, item: Item, rename: bool, size: f32) -> egui::Response {
        // Item definitions #22/2619 → FoundationImages #1408 → BuilderIcons Migration #191.
        let (label, glyph) = match item {
            Item::Catalog => ("Marketplace", "shop"),
            Item::Profile => ("Profile", "avatar"),
            Item::Friends => (match rename { true => "Connections", false => "Friends" }, "connections"),
            Item::Groups => ("Communities", "groups"),
            Item::Inventory => ("Inventory", "inventory"),
            Item::Messages => ("Messages", "messages"),
            Item::CreateGames => ("Create", "create"),
            Item::Blog => ("Newsroom", "news"),
            Item::GiftCards => ("Gift Cards", "gift-card"),
            Item::Learn => ("Learn", "learn"),
            Item::Settings => ("Settings", "settings"),
            Item::About => ("About", "about"),
            Item::SafetySupport => ("Help & Safety", "safety"),
            Item::LoginCode => ("Quick Login", "quick-login"),
            Item::Terms => ("Terms", ""),
            Item::LogOut | Item::Unknown => unreachable!(),
        };
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
        ui.painter().rect_filled(rect, 8, style::colors(ui.ctx()).hover);
        let now = ui.input(|input| input.time);
        let target = match response.hovered() || response.has_focus() { true => 0.08_f32, false => 0.0 };
        let hover_id = response.id.with("menu-hover");
        let (previous, velocity, time) = ui.ctx().data_mut(|data| data.get_temp::<(f32, f32, f64)>(hover_id)).unwrap_or((0.0, 0.0, now));
        // MenuTile #4282: critically damped spring, frequency 6 Hz; press hides the mask instantly.
        let dt = (now - time) as f32;
        let omega = std::f32::consts::TAU * 6.0;
        let displacement = previous - target;
        let coefficient = velocity + omega * displacement;
        let decay = (-omega * dt).exp();
        let (alpha, velocity) = match (response.is_pointer_button_down_on(), ui.ctx().global_style().animation_time == 0.0) {
            (true, _) => (0.0, 0.0),
            (false, true) => (target, 0.0),
            (false, false) => (target + (displacement + coefficient * dt) * decay, (velocity - omega * coefficient * dt) * decay),
        };
        ui.ctx().data_mut(|data| data.insert_temp(hover_id, (alpha, velocity, now)));
        if (alpha - target).abs() > 0.0001 || velocity.abs() > 0.0001 { ui.ctx().request_repaint(); }
        let state = style::colors(ui.ctx()).state;
        ui.painter().rect_filled(rect, 8, egui::Color32::from_rgba_unmultiplied(state.r(), state.g(), state.b(), (alpha * 255.0).round() as u8));
        let font = FontId::new(20.0, egui::FontFamily::Name("bold".into()));
        let line_height = ui.fonts_mut(|fonts| fonts.row_height(&font));
        let mut job = egui::text::LayoutJob::simple(label.into(), font, style::colors(ui.ctx()).content, size - 24.0);
        job.halign = egui::Align::Center;
        job.wrap.max_rows = 2;
        job.wrap.break_anywhere = false;
        let title = ui.painter().layout_job(job);
        let title_y = rect.center().y - line_height / 2.0 + match glyph.is_empty() { true => 0.0, false => 28.0 };
        if !glyph.is_empty() {
            let icon = Rect::from_center_size(rect.center() - Vec2::new(0.0, 4.0 + line_height / 2.0), Vec2::splat(48.0));
            style::icon(ui.painter(), icon, glyph, style::colors(ui.ctx()).content);
        }
        ui.painter().galley(Pos2::new(rect.center().x, title_y), title, style::colors(ui.ctx()).content);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label));
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn more_grid_matches_original_floor_calculations() {
        for (width, padding, columns, cell) in [(1376.0, 226.0, 5, 165.0), (1020.0, 48.0, 5, 165.0),
            (736.0, 48.0, 3, 197.0), (416.0, 48.0, 2, 148.0)] {
            let grid = Grid::new(width);
            assert_eq!((grid.padding, grid.columns, grid.cell), (padding, columns, cell));
        }
    }

    #[test]
    fn qr_policy_does_not_infer_link_sharing_or_enable_missing_flags() {
        let mut more = More::new(false);
        assert!(!more.profile_qr_enabled());
        more.use_policy_json(r#"{"EnableProfileQrCode":true,"ProfileShareLinkEnabled":false,"ProfileCopyLinkEnabled":false}"#);
        assert!(more.profile_qr_enabled());
        more.use_policy_json(r#"{"EnableProfileQrCode":false,"ProfileShareLinkEnabled":true}"#);
        assert!(!more.profile_qr_enabled());
        more.use_policy_json(r#"{"ProfileShareEnabled":true}"#);
        assert!(!more.profile_qr_enabled());
    }

    #[test]
    fn policy_results_from_previous_generation_are_discarded() {
        let mut more = More::new(true);
        more.generation = 1;
        more.loading = true;
        more.tx.send((0, Err("outdated".into()))).unwrap();
        more.poll();
        assert!(more.error.is_none() && more.loading);
        more.tx.send((1, Ok(Policy { enable_profile_qr_code: None, more_page_content: None, about_page_type: None, settings_page_type: None, enable_notification_preferences_page: None, rename_payments_to_spending_tab: None, rename_friends: None, terms_of_use_link: None, gift_card_source_ref_override: None }))).unwrap();
        more.poll();
        assert!(more.policy.is_some() && !more.loading);
    }

    #[test]
    fn captured_policy_keeps_server_order_and_rejects_malformed_menu_without_values() {
        let policy: Policy = crate::diagnostics::json(include_bytes!("../tests/fixtures/app-policy-guest.json"), POLICY_URL).unwrap();
        let menu = policy.more_page_content.unwrap();
        assert_eq!(menu.navigation.iter().filter(|item| **item != Item::Unknown).copied().collect::<Vec<_>>(),
            vec![Item::Catalog, Item::Profile, Item::Friends, Item::Groups, Item::Inventory, Item::Messages,
                Item::CreateGames, Item::Blog, Item::Learn, Item::Settings, Item::About, Item::SafetySupport, Item::LoginCode]);
        assert_eq!(menu.action, vec![Item::LogOut]);
        assert_eq!(policy.rename_friends, Some(true));
        let error = crate::diagnostics::json::<Policy>(br#"{"MorePageContent":{"Navigation":"private-rejected-value","Action":[]}}"#, POLICY_URL).err().unwrap();
        assert!(error.contains("MorePageContent.Navigation"));
        assert!(!error.contains("private-rejected-value"));
    }

    #[test]
    fn about_route_requires_a_reconstructed_policy_variant() {
        let mut more = More::new(true);
        assert!(!more.about_available());
        more.use_reference_policy();
        assert!(more.about_available());
        more.policy = Some(crate::diagnostics::json(br#"{"AboutPageType":"CJVAbout"}"#, POLICY_URL).unwrap());
        assert!(!more.about_available());
    }

    #[test]
    fn settings_policy_defaults_missing_type_but_does_not_substitute_unknown_or_console_variants() {
        let mut more = More::new(true);
        assert!(more.settings_menu().is_none());
        more.use_reference_policy();
        let menu = more.settings_menu().unwrap();
        assert!(menu.page_type == crate::settings::PageType::Settings);
        assert!(menu.enable_notifications && menu.rename_billing);
        for variant in ["Settings", "CJVSettings", "TenFootSettings", "future-settings"] {
            let json = serde_json::json!({"SettingsPageType": variant});
            more.policy = Some(crate::diagnostics::json(json.to_string().as_bytes(), POLICY_URL).unwrap());
            assert_eq!(more.settings_menu().is_some(), matches!(variant, "Settings" | "CJVSettings"));
        }
    }
    #[test]
    fn policy_status_keeps_loading_offline_and_retry_states_on_nested_pages() {
        for (offline, loading, error, expected) in [
            (true, false, None, "Offline"),
            (false, true, None, "Loading…"),
            (false, false, Some("Could not reach Roblox."), "Could not reach Roblox."),
        ] {
            let ctx = egui::Context::default();
            let mut more = More::new(offline);
            more.requested = true;
            more.loading = loading;
            more.error = error.map(str::to_owned);
            let mut output = ctx.run_ui(Default::default(), |ui| { assert!(more.show_status(ui, 60.0)); });
            output.textures_delta.clear();
            let labels = output.shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text()), _ => None,
            }).collect::<Vec<_>>();
            assert!(labels.contains(&expected));
            assert_eq!(labels.contains(&"Retry"), error.is_some());
        }
    }

    #[test]
    #[ignore = "read-only app policy network contract"]
    fn live_more_policy_contract() {
        let ctx = egui::Context::default();
        let mut more = More::new(false);
        let mut output = ctx.run_ui(Default::default(), |ui| { assert!(more.show_status(ui, 60.0)); });
        output.textures_delta.clear();
        assert!(more.loading && more.requested);
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if text.galley.text() == "Loading…")));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(35);
        while more.loading && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
            more.poll();
        }
        assert!(!more.loading, "App policy request did not finish.");
        assert!(more.error.is_none(), "{}", more.error.as_deref().unwrap_or_default());
        assert!(more.settings_menu().is_some());
        let menu = more.policy.unwrap().more_page_content.unwrap();
        assert!(menu.navigation.contains(&Item::Settings));
        assert!(menu.action.contains(&Item::LogOut));
    }
}
