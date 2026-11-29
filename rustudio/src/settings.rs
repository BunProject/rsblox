use egui::{FontId, Pos2, Rect, Sense, Stroke, Vec2};
use serde::{Deserialize, Serialize};
use crate::style;

#[derive(Clone, Copy, Default, Deserialize, PartialEq)]
pub(crate) enum PageType {
    #[default]
    Settings,
    CJVSettings,
    #[serde(other)]
    Unknown,
}

// GetItemsInPage #22/2618 inputs. Runtime layer/flag selection is not inferred from public policy.
#[derive(Default)]
pub(crate) struct Menu {
    pub page_type: PageType,
    pub show_parental_controls: bool,
    pub hide_billing: bool,
    pub show_robux: bool,
    pub gate_notifications: bool,
    pub enable_notifications: bool,
    pub rename_billing: bool,
}

impl Menu {
    fn rows(&self) -> Vec<(&'static str, bool)> {
        let mut rows = vec![("Account Info", false), ("Security", false), ("Privacy & content maturity", false)];
        if self.page_type == PageType::CJVSettings { return rows; }
        if self.show_parental_controls { rows.push(("Parental Controls", false)); }
        if !self.hide_billing { rows.push((match self.rename_billing { true => "Spending", false => "Billing" }, false)); }
        rows.push(("Subscriptions", false));
        if self.show_robux { rows.push(("Robux", false)); }
        if !self.gate_notifications || self.enable_notifications { rows.push(("Notifications", false)); }
        rows.push(("Device Preferences", true));
        rows
    }

    pub fn show(&self, ui: &mut egui::Ui) -> bool {
        let rows = self.rows();
        // Account/security/payment destinations are not replaced by the app's sign-in dialog.
        crate::menu_list::show(ui, "settings-row", &rows).is_some()
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ColorMode {
    System,
    #[default]
    Dark,
    Light,
}

impl ColorMode {
    fn label(self) -> &'static str {
        match self { Self::System => "System", Self::Dark => "Dark", Self::Light => "Light" }
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Preferences {
    pub reduced_motion: bool,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    color_modes: std::collections::BTreeMap<String, ColorMode>,
    #[serde(skip)]
    user: Option<u64>,
}

impl Preferences {
    pub fn load(storage: Option<&dyn eframe::Storage>) -> Self {
        storage.and_then(|storage| storage.get_string("device-preferences"))
            .and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default()
    }

    pub fn save(&self, storage: &mut dyn eframe::Storage) {
        storage.set_string("device-preferences", serde_json::to_string(self).unwrap());
    }

    pub fn color_mode(&self) -> ColorMode {
        self.color_modes.get(&self.user.map(|user| user.to_string()).unwrap_or_default()).copied().unwrap_or_default()
    }

    pub fn set_user(&mut self, ctx: &egui::Context, user: Option<u64>) {
        if self.user == user { return; }
        self.user = user;
        self.apply(ctx);
    }

    pub fn select_color_mode(&mut self, ctx: &egui::Context, mode: ColorMode) {
        self.color_modes.insert(self.user.map(|user| user.to_string()).unwrap_or_default(), mode);
        self.apply(ctx);
    }

    pub fn apply(&self, ctx: &egui::Context) {
        ctx.set_theme(match self.color_mode() {
            ColorMode::System => egui::ThemePreference::System,
            ColorMode::Dark => egui::ThemePreference::Dark,
            ColorMode::Light => egui::ThemePreference::Light,
        });
        for theme in [egui::Theme::Dark, egui::Theme::Light] {
            ctx.style_mut_of(theme, |style| {
                style.animation_time = match self.reduced_motion { true => 0.0, false => egui::Style::default().animation_time };
            });
        }
        ctx.request_repaint();
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        let colors = style::colors(ui.ctx());
        let width = (ui.available_width().min(1144.0) - 120.0).max(0.0);
        let left = ui.min_rect().left() + (ui.available_width() - width) / 2.0;
        let heading_font = FontId::new(20.16, egui::FontFamily::Name("bold".into()));
        ui.add_space(40.0);
        let top = ui.cursor().top();
        let stacked = width < 620.0;
        let heading = ui.painter().layout("Color mode".into(), heading_font.clone(), colors.content, width);
        let description = ui.painter().layout("Choose a color mode.".into(), FontId::proportional(15.12), colors.muted,
            match stacked { true => width, false => width * 0.65 });
        let info_height = heading.size().y + 6.0 + description.size().y;
        let control = Rect::from_min_size(Pos2::new(match stacked { true => left, false => left + width - 310.0 },
            top + match stacked { true => info_height + 10.0, false => 0.0 }), Vec2::new(match stacked { true => width, false => 310.0 }, 48.0));
        ui.allocate_rect(Rect::from_min_max(Pos2::new(left, top), Pos2::new(left + width, control.bottom().max(top + info_height))), Sense::hover());
        ui.painter().galley(Pos2::new(left, top), heading.clone(), colors.content);
        ui.painter().galley(Pos2::new(left, top + heading.size().y + 6.0), description, colors.muted);
        let response = ui.interact(control, ui.id().with("color-mode"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, ui.is_enabled(), "Color mode"));
        ui.painter().rect_stroke(control, 8, Stroke::new(1.0, colors.divider), egui::StrokeKind::Inside);
        if response.hovered() || response.has_focus() || response.is_pointer_button_down_on() {
            ui.painter().rect_filled(control, 8, match response.is_pointer_button_down_on() { true => colors.state_press, false => colors.state_hover });
        }
        ui.painter().text(control.left_center() + Vec2::new(12.0, 0.0), egui::Align2::LEFT_CENTER,
            self.color_mode().label(), heading_font.clone(), colors.content);
        let popup = egui::Popup::menu(&response).width(control.width()).frame(egui::Frame::NONE
            .fill(colors.background).corner_radius(8).stroke(Stroke::new(1.0, colors.divider)));
        let open = popup.is_open();
        style::icon(ui.painter(), Rect::from_center_size(control.right_center() - Vec2::new(32.0, 0.0), Vec2::splat(24.0)),
            match open { true => "up", false => "down" }, colors.content);
        popup.show(|ui| {
            let modes = [ColorMode::System, ColorMode::Dark, ColorMode::Light];
            let selection_id = response.id.with("keyboard-selection");
            if response.clicked() { ui.ctx().data_mut(|data| data.remove::<usize>(selection_id)); }
            let direction = ui.input_mut(|input| match (
                input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
            ) {
                (true, _) => Some(1),
                (_, true) => Some(modes.len() - 1),
                _ => None,
            });
            if direction.is_some() { ui.memory_mut(|memory| memory.move_focus(egui::FocusDirection::None)); }
            let focused = direction.map(|direction| {
                let current = ui.ctx().data(|data| data.get_temp::<usize>(selection_id))
                    .unwrap_or_else(|| modes.iter().position(|mode| *mode == self.color_mode()).unwrap());
                (current + direction) % modes.len()
            });
            ui.spacing_mut().item_spacing.y = 0.0;
            for (index, mode) in modes.into_iter().enumerate() {
                let (rect, response) = ui.allocate_exact_size(Vec2::new(control.width(), 48.0), Sense::click());
                if focused == Some(index) { response.request_focus(); }
                if response.has_focus() { ui.ctx().data_mut(|data| data.insert_temp(selection_id, index)); }
                response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, ui.is_enabled(), self.color_mode() == mode, mode.label()));
                if response.hovered() || response.has_focus() {
                    ui.painter().rect_filled(rect, 8, colors.state_hover);
                }
                ui.painter().text(rect.left_center() + Vec2::new(12.0, 0.0), egui::Align2::LEFT_CENTER, mode.label(), heading_font.clone(), colors.content);
                if response.clicked() {
                    self.select_color_mode(ui.ctx(), mode);
                    ui.close();
                }
            }
        });
        ui.add_space(20.0);
        let divider = Rect::from_min_size(Pos2::new(left, ui.cursor().top()), Vec2::new(width, 1.0));
        ui.allocate_rect(divider, Sense::hover());
        ui.painter().rect_filled(divider, 0, colors.divider);
        ui.add_space(20.0);
        let top = ui.cursor().top();
        let heading = ui.painter().layout("Reduce motion".into(), heading_font, colors.content, width);
        let description = ui.painter().layout("Stop or reduce motion effects".into(), FontId::proportional(15.12), colors.muted, width * 0.65);
        let height = (heading.size().y + 6.0 + description.size().y).max(24.0);
        ui.allocate_rect(Rect::from_min_size(Pos2::new(left, top), Vec2::new(width, height)), Sense::hover());
        ui.painter().galley(Pos2::new(left, top), heading.clone(), colors.content);
        ui.painter().galley(Pos2::new(left, top + heading.size().y + 6.0), description, colors.muted);
        // Foundation Toggle Large #1021: 44x24 track; Medium knob; checked checkmark.
        let rect = Rect::from_min_size(Pos2::new(left + width - 44.0, top), Vec2::new(44.0, 24.0));
        let response = ui.interact(rect, ui.id().with("reduced-motion"), Sense::click());
        if response.clicked() {
            response.request_focus();
            self.reduced_motion = !self.reduced_motion;
            self.apply(ui.ctx());
        }
        response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), self.reduced_motion, "Reduce motion"));
        let track = match self.reduced_motion { true => colors.text, false => colors.border };
        ui.painter().rect_filled(rect, 12, track);
        if response.hovered() || response.is_pointer_button_down_on() {
            ui.painter().rect_filled(rect, 12, match response.is_pointer_button_down_on() { true => colors.state_press, false => colors.state_hover });
        }
        let now = ui.input(|input| input.time);
        let target = match self.reduced_motion { true => 1.0, false => 0.0 };
        let animation = response.id.with("toggle-position");
        let (previous, velocity, time) = ui.ctx().data(|data| data.get_temp::<(f32, f32, f64)>(animation)).unwrap_or((target, 0.0, now));
        let dt = (now - time) as f32;
        let omega = std::f32::consts::TAU * 4.0;
        let displacement = previous - target;
        let coefficient = velocity + omega * displacement;
        let decay = (-omega * dt).exp();
        let (position, velocity) = match self.reduced_motion {
            true => (target, 0.0),
            false => (target + (displacement + coefficient * dt) * decay, (velocity - omega * coefficient * dt) * decay),
        };
        ui.ctx().data_mut(|data| data.insert_temp(animation, (position, velocity, now)));
        if (position - target).abs() > 0.0001 || velocity.abs() > 0.0001 { ui.ctx().request_repaint(); }
        let knob = Pos2::new(rect.left() + 12.0 + 20.0 * position, rect.center().y);
        let knob_color = match (self.reduced_motion, ui.ctx().theme()) {
            (true, egui::Theme::Light) => egui::Color32::WHITE,
            (true, egui::Theme::Dark) => egui::Color32::from_rgb(32, 34, 39),
            _ => colors.text,
        };
        ui.painter().circle_filled(knob, 10.0, knob_color);
        if self.reduced_motion {
            style::icon(ui.painter(), Rect::from_center_size(knob, Vec2::splat(16.0)), "check", colors.text);
        }
        if response.has_focus() {
            ui.painter().rect_stroke(rect.expand(2.0), 14, Stroke::new(1.0, colors.content), egui::StrokeKind::Outside);
        }
        response.on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.add_space(40.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_list_preserves_original_order_and_conditional_rows() {
        let menu = Menu::default();
        assert_eq!(menu.rows().iter().map(|row| row.0).collect::<Vec<_>>(),
            ["Account Info", "Security", "Privacy & content maturity", "Billing", "Subscriptions", "Notifications", "Device Preferences"]);
        let menu = Menu { show_parental_controls: true, hide_billing: true, show_robux: true,
            gate_notifications: true, enable_notifications: false, ..Default::default() };
        assert_eq!(menu.rows().iter().map(|row| row.0).collect::<Vec<_>>(),
            ["Account Info", "Security", "Privacy & content maturity", "Parental Controls", "Subscriptions", "Robux", "Device Preferences"]);
        assert_eq!(Menu { page_type: PageType::CJVSettings, ..Default::default() }.rows().len(), 3);
    }

    #[test]
    fn color_mode_restores_per_user_and_system_updates_do_not_reset_motion() {
        let ctx = egui::Context::default();
        style::install(&ctx);
        let mut preferences: Preferences = serde_json::from_str("{\"reduced_motion\":true}").unwrap();
        preferences.select_color_mode(&ctx, ColorMode::Light);
        preferences.set_user(&ctx, Some(12));
        assert_eq!(preferences.color_mode(), ColorMode::Dark);
        preferences.select_color_mode(&ctx, ColorMode::System);
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            let mut output = ctx.run_ui(egui::RawInput { system_theme: Some(theme), ..Default::default() }, |_ui| {});
            output.textures_delta.clear();
            assert_eq!(ctx.theme(), theme);
            assert_eq!(ctx.global_style().animation_time, 0.0);
            assert_eq!(style::colors(&ctx).background, match theme { egui::Theme::Light => egui::Color32::WHITE, egui::Theme::Dark => style::BACKGROUND });
        }
        preferences.set_user(&ctx, Some(34));
        assert_eq!(preferences.color_mode(), ColorMode::Dark);
        preferences.select_color_mode(&ctx, ColorMode::Light);
        let serialized = serde_json::to_string(&preferences).unwrap();
        let mut restored: Preferences = serde_json::from_str(&serialized).unwrap();
        assert!(restored.reduced_motion);
        assert_eq!(restored.color_mode(), ColorMode::Light);
        restored.set_user(&ctx, Some(12));
        assert_eq!(restored.color_mode(), ColorMode::System);
        restored.set_user(&ctx, Some(34));
        assert_eq!(restored.color_mode(), ColorMode::Light);
        restored.set_user(&ctx, Some(56));
        assert_eq!(restored.color_mode(), ColorMode::Dark);
        restored.set_user(&ctx, None);
        assert_eq!(restored.color_mode(), ColorMode::Light);
        assert!(restored.reduced_motion);
    }
}
