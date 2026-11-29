use egui::{FontId, Pos2, Rect, Sense, Vec2};
use crate::style;

// 0.748 deferred #16282: BackButton, BuyRobuxButton, NotificationsButton; no search box.
pub(crate) fn header(ui: &mut egui::Ui, show_actions: bool) -> bool {
    let mut back = false;
    ui.horizontal_centered(|ui| {
        // Bundled #49685/#49702: back button width 28, IconSize.Medium (36).
        let (rect, response) = ui.allocate_exact_size(Vec2::new(28.0, ui.available_height()), Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), "Back"));
        let state = match (response.is_pointer_button_down_on(), response.hovered() || response.has_focus()) {
            (true, _) => style::colors(ui.ctx()).state_press,
            (false, true) => style::colors(ui.ctx()).state_hover,
            _ => egui::Color32::TRANSPARENT,
        };
        ui.painter().rect_filled(rect, 8, state);
        style::icon(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(36.0)), "back", style::colors(ui.ctx()).text);
        back = response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Back").clicked();
        if !show_actions { return; }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_enabled_ui(false, |ui| {
                for (glyph, label) in [("bell", "Notifications"), ("robux", "Robux")] {
                    let (rect, response) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::click());
                    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, false, label));
                    style::icon(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(36.0)), glyph, style::colors(ui.ctx()).text);
                    response.on_hover_text(label);
                }
            });
        });
    });
    back
}

pub(crate) fn show(ui: &mut egui::Ui) -> bool {
    match crate::menu_list::show(ui, "about-row", &[
        ("About Us", true), ("Careers", true), ("Parents", true), ("App Information", true),
    ]) {
        Some(3) => true,
        Some(index) => {
            let url = ["https://www.roblox.com/info/about-us?locale=", "https://www.roblox.com/info/jobs?locale=", "https://www.roblox.com/info/parents?locale="][index];
            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
            false
        }
        None => false,
    }
}

// Deferred #2862, #2857 and #2858: inline version labels, divider, then wrapped licenses.
pub(crate) fn information(ui: &mut egui::Ui) {
    let width = (ui.available_width().min(1144.0) - 120.0).max(0.0);
    let left = ui.min_rect().left() + (ui.available_width() - width) / 2.0;
    ui.add_space(40.0);
    let content = Rect::from_min_size(Pos2::new(left, ui.cursor().top()), Vec2::new(width, ui.available_height()));
    ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let mut version = egui::text::LayoutJob::default();
        for (text, color) in [("Version: ", style::colors(ui.ctx()).text), (env!("CARGO_PKG_VERSION"), style::colors(ui.ctx()).muted)] {
            version.append(text, 0.0, egui::TextFormat {
                font_id: FontId::proportional(18.0), line_height: Some(20.0), color, ..Default::default()
            });
        }
        ui.add(egui::Label::new(version).wrap());
        // No invented CoreScript version, engine channel or Roblox build hash in a native client.
        ui.add_space(16.0);
        let (divider, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), Sense::hover());
        ui.painter().rect_filled(divider, 0, style::colors(ui.ctx()).divider);
        ui.add_space(12.0);
        ui.label(egui::RichText::new("Licensing").size(18.0).line_height(Some(20.0)).color(style::colors(ui.ctx()).text));
        for (name, license) in [
            ("rsblox", include_str!("../LICENSE")),
            ("rustudio", include_str!("../upstream/LICENSE-MIT")),
            ("Tabler Icons", include_str!("../upstream/assets/tabler/LICENSE")),
        ] {
            ui.add_space(12.0);
            ui.label(egui::RichText::new(name).size(15.0).line_height(Some(18.0)).color(style::colors(ui.ctx()).text));
            ui.add(egui::Label::new(egui::RichText::new(license.trim_end_matches('\n')).size(15.0)
                .line_height(Some(18.0)).color(style::colors(ui.ctx()).muted)).wrap());
        }
    });
    ui.add_space(40.0);
}
