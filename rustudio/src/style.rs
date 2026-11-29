use egui::{Color32, FontFamily, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2};

// Windows 0.748: RbxDesignFoundations 4.0.11 Default/Dark, proto #0.
// See docs/UI-PARITY.md for the decoded token/component mapping.
pub const BACKGROUND: Color32 = Color32::from_rgb(18, 18, 21);
pub const SURFACE: Color32 = Color32::from_rgb(25, 26, 31);
pub const HOVER: Color32 = Color32::from_rgb(39, 41, 48);
pub const BORDER: Color32 = Color32::from_rgba_unmultiplied_const(208, 217, 251, 31);
pub const TEXT: Color32 = Color32::from_rgb(247, 247, 248);
pub const CONTENT: Color32 = Color32::from_rgb(213, 215, 221);
pub const MUTED: Color32 = Color32::from_rgb(188, 190, 200);
pub const BLUE: Color32 = Color32::from_rgb(51, 95, 255);
pub const STATE_HOVER: Color32 = Color32::from_rgba_unmultiplied_const(208, 217, 251, 20);
pub const STATE_PRESS: Color32 = Color32::from_rgba_unmultiplied_const(208, 217, 251, 31);

#[derive(Clone, Copy)]
pub struct Colors {
    pub background: Color32,
    pub surface: Color32,
    pub hover: Color32,
    pub border: Color32,
    pub text: Color32,
    pub content: Color32,
    pub muted: Color32,
    pub state: Color32,
    pub state_hover: Color32,
    pub state_press: Color32,
    pub divider: Color32,
}

impl Colors {
    fn for_theme(theme: egui::Theme) -> Self {
        if theme == egui::Theme::Light {
            return Self {
                background: Color32::WHITE,
                surface: Color32::from_rgb(247, 247, 248),
                hover: Color32::from_rgb(247, 247, 248),
                border: Color32::from_rgba_unmultiplied_const(27, 37, 75, 31),
                text: Color32::from_rgb(32, 34, 39),
                content: Color32::from_rgb(73, 77, 90),
                muted: Color32::from_rgb(106, 111, 129),
                state: Color32::from_rgb(27, 37, 75),
                state_hover: Color32::from_rgba_unmultiplied_const(27, 37, 75, 20),
                state_press: Color32::from_rgba_unmultiplied_const(27, 37, 75, 31),
                divider: Color32::from_rgba_unmultiplied_const(27, 37, 75, 41),
            };
        }
        Self {
            background: BACKGROUND, surface: SURFACE, hover: HOVER, border: BORDER,
            text: TEXT, content: CONTENT, muted: MUTED,
            state: Color32::from_rgb(208, 217, 251),
            state_hover: STATE_HOVER, state_press: STATE_PRESS,
            divider: Color32::from_rgba_unmultiplied_const(208, 217, 251, 41),
        }
    }
}

pub fn colors(ctx: &egui::Context) -> Colors {
    Colors::for_theme(ctx.theme())
}

pub fn install(ctx: &egui::Context) {
    // Roblox GuiButton.Activated is not limited to egui's 0.8-second mouse click window.
    ctx.options_mut(|options| options.input_options.max_click_duration = f64::INFINITY);
    // Reuse rustudio's MIT-licensed Tabler font as an offline fallback.
    let mut fonts = egui::FontDefinitions::default();
    let font_dir = asset_dir();
    fonts.font_data.insert("icons".into(), std::sync::Arc::new(egui::FontData::from_static(
        include_bytes!("../upstream/assets/tabler/tabler-icons.ttf"),
    )));
    fonts.families.insert(FontFamily::Name("icons".into()), vec!["icons".into()]);
    for (key, file, family) in [
        ("builder", "BuilderSans-Regular.otf", FontFamily::Proportional),
        ("bold", "BuilderSans-Bold.otf", FontFamily::Name("bold".into())),
        ("medium", "BuilderSans-Medium.otf", FontFamily::Name("medium".into())),
        ("extra-bold", "BuilderSans-ExtraBold.otf", FontFamily::Name("extra-bold".into())),
    ] {
        if let Ok(bytes) = std::fs::read(font_dir.join(file)) {
            fonts.font_data.insert(key.into(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
            fonts.families.entry(family).or_default().insert(0, key.into());
        }
    }
    let proportional = fonts.families[&FontFamily::Proportional].clone();
    for family in ["medium", "bold", "extra-bold"] {
        fonts.families.entry(FontFamily::Name(family.into())).or_default().extend(proportional.clone());
    }
    for (family, file) in [
        ("builder-icons", "BuilderIcons-Regular.ttf"),
        ("builder-icons-filled", "BuilderIcons-Filled.ttf"),
    ] {
        let bytes = std::fs::read(font_dir.join(file)).ok();
        ctx.data_mut(|data| data.insert_temp(egui::Id::new(family), bytes.is_some()));
        if let Some(bytes) = bytes {
            fonts.font_data.insert(family.into(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
            fonts.families.insert(FontFamily::Name(family.into()), vec![family.into()]);
        }
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Dark);
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        let colors = Colors::for_theme(theme);
        let mut style = (*ctx.style_of(theme)).clone();
        style.visuals = match theme { egui::Theme::Dark => egui::Visuals::dark(), egui::Theme::Light => egui::Visuals::light() };
        style.visuals.panel_fill = colors.background;
        style.visuals.window_fill = colors.surface;
        style.visuals.extreme_bg_color = colors.background;
        style.visuals.override_text_color = None;
        style.visuals.widgets.noninteractive.fg_stroke.color = colors.content;
        style.visuals.widgets.inactive.fg_stroke.color = colors.content;
        style.visuals.widgets.hovered.fg_stroke.color = colors.content;
        style.visuals.weak_text_color = Some(colors.muted);
        style.visuals.widgets.active.fg_stroke.color = colors.text;
        style.visuals.selection.bg_fill = BLUE;
        style.visuals.selection.stroke.color = TEXT;
        style.visuals.widgets.inactive.bg_fill = colors.hover;
        style.visuals.widgets.inactive.weak_bg_fill = colors.hover;
        style.visuals.widgets.inactive.bg_stroke = Stroke::NONE;
        style.visuals.widgets.hovered.weak_bg_fill = colors.state_hover;
        style.visuals.widgets.active.weak_bg_fill = colors.state_press;
        style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, colors.border);
        style.visuals.window_corner_radius = egui::CornerRadius::same(12);
        style.spacing.item_spacing = Vec2::new(12.0, 10.0);
        style.spacing.button_padding = Vec2::new(14.0, 9.0);
        style.text_styles.insert(egui::TextStyle::Body, FontId::proportional(16.0));
        style.text_styles.insert(egui::TextStyle::Button, FontId::proportional(15.0));
        style.text_styles.insert(egui::TextStyle::Heading, FontId::new(24.0, FontFamily::Name("bold".into())));
        ctx.set_style_of(theme, style);
    }
}

pub fn asset_dir() -> std::path::PathBuf {
    if let Some(directory) = std::env::var_os("RSBLOX_FONT_DIR") { return directory.into(); }
    if let Ok(executable) = std::env::current_exe() {
        let directory = executable.parent().unwrap().join(".rsblox/fonts");
        if directory.is_dir() { return directory; }
    }
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".rsblox/fonts")
}

pub fn bold(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, FontFamily::Name("bold".into())))
}

pub fn icon(painter: &egui::Painter, rect: Rect, name: &str, color: Color32) {
    icon_variant(painter, rect, name, color, false);
}

pub fn icon_variant(painter: &egui::Painter, rect: Rect, name: &str, color: Color32, checked: bool) {
    let builder = painter.ctx().data(|data| data.get_temp::<bool>(egui::Id::new("builder-icons"))).unwrap_or(false);
    let (original, fallback) = match name {
        "check" => ('\u{f120}', '\u{ea5e}'),
        "verified" => ('\u{f214}', '\u{ea5e}'),
        "shop" => ('\u{f1d8}', '\u{eaaf}'),
        "groups" => ('\u{f1fb}', '\u{ebf2}'),
        "inventory" => ('\u{f113}', '\u{ea77}'),
        "image-unavailable" => ('\u{f175}', '\u{eb0a}'),
        "gift-card" => ('\u{f15d}', '\u{f3aa}'),
        "messages" => ('\u{f1e1}', '\u{eae5}'),
        "create" => ('\u{f1e6}', '\u{eb0b}'),
        "news" => ('\u{f150}', '\u{eafd}'),
        "learn" => ('\u{f1a4}', '\u{ea39}'),
        "about" => ('\u{f12b}', '\u{eac5}'),
        "safety" => ('\u{f1d4}', '\u{eb00}'),
        "quick-login" => ('\u{f238}', '\u{eae2}'),
        "home" => ('\u{f174}', '\u{eac1}'),
        "charts" => ('\u{f239}', '\u{ea59}'),
        "avatar" => ('\u{f19f}', '\u{eb4d}'),
        "party" => ('\u{f20f}', '\u{ebf2}'),
        "connections" => ('\u{f20e}', '\u{ebf2}'),
        "more" => ('\u{f131}', '\u{ea95}'),
        "search" => ('\u{f182}', '\u{eb1c}'),
        "clear" => ('\u{f133}', '\u{ea6a}'),
        "bell" => ('\u{f115}', '\u{ea35}'),
        "settings" => ('\u{f15c}', '\u{eb20}'),
        "robux" => ('\u{f1d2}', '\u{ec02}'),
        "right" => ('\u{f124}', '\u{ea61}'),
        "left" => ('\u{f123}', '\u{ea60}'),
        "down" => ('\u{f122}', '\u{ea5f}'),
        "up" => ('\u{f125}', '\u{ea62}'),
        "back" => ('\u{f105}', '\u{ea19}'),
        "plus" => ('\u{f1b8}', '\u{eb0b}'),
        "like" => ('\u{f1ff}', '\u{eb3c}'),
        "play" => ('\u{f1b6}', '\u{ed46}'),
        _ => ('\u{f1f9}', '\u{ea95}'),
    };
    let (glyph, family) = match builder {
        true => (original, match checked && painter.ctx().data(|data| data.get_temp::<bool>(egui::Id::new("builder-icons-filled"))).unwrap_or(false) {
            true => "builder-icons-filled",
            false => "builder-icons",
        }),
        false => (fallback, "icons"),
    };
    painter.text(rect.center(), egui::Align2::CENTER_CENTER, glyph, FontId::new(rect.width().min(rect.height()), FontFamily::Name(family.into())), color);
}

pub fn icon_button(ui: &mut egui::Ui, name: &str, tooltip: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
    let state = match (response.is_pointer_button_down_on(), response.hovered() || response.has_focus()) {
        (true, _) => colors(ui.ctx()).state_press,
        (false, true) => colors(ui.ctx()).state_hover,
        _ => Color32::TRANSPARENT,
    };
    ui.painter().rect_filled(rect, 8, state);
    icon(ui.painter(), rect.shrink(7.0), name, colors(ui.ctx()).text);
    response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tooltip)
}

pub fn logo(painter: &egui::Painter, center: Pos2, size: f32, background: Color32) {
    let rotate = |x: f32, y: f32| {
        let angle = 15_f32.to_radians();
        center + Vec2::new(x * angle.cos() - y * angle.sin(), x * angle.sin() + y * angle.cos()) * size
    };
    for (radius, color) in [(0.48, colors(painter.ctx()).text), (0.14, background)] {
        painter.add(egui::Shape::convex_polygon(
            vec![rotate(-radius, -radius), rotate(radius, -radius), rotate(radius, radius), rotate(-radius, radius)],
            color, Stroke::NONE,
        ));
    }
}
