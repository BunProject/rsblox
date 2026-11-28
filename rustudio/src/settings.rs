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

#[derive(Default, Deserialize, Serialize)]
pub(crate) struct Preferences {
    pub reduced_motion: bool,
}

impl Preferences {
    pub fn load(storage: Option<&dyn eframe::Storage>) -> Self {
        storage.and_then(|storage| storage.get_string("device-preferences"))
            .and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default()
    }

    pub fn save(&self, storage: &mut dyn eframe::Storage) {
        storage.set_string("device-preferences", serde_json::to_string(self).unwrap());
    }

    pub fn apply(&self, ctx: &egui::Context) {
        let mut style = (*ctx.global_style()).clone();
        style.animation_time = match self.reduced_motion { true => 0.0, false => egui::Style::default().animation_time };
        ctx.set_global_style(style);
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        // fGo #22/2828: non-spatial reduced-motion row, fGx #2679 header/description/control.
        let width = (ui.available_width().min(1144.0) - 120.0).max(0.0);
        let left = ui.min_rect().left() + (ui.available_width() - width) / 2.0;
        ui.add_space(40.0);
        let top = ui.cursor().top();
        let heading = ui.painter().layout("Reduce motion".into(), FontId::new(20.16, egui::FontFamily::Name("bold".into())), style::CONTENT, width);
        let description = ui.painter().layout("Stop or reduce motion effects".into(), FontId::proportional(15.12), style::MUTED, width * 0.65);
        let height = (heading.size().y + 6.0 + description.size().y).max(24.0);
        ui.allocate_rect(Rect::from_min_size(Pos2::new(left, top), Vec2::new(width, height)), Sense::hover());
        ui.painter().galley(Pos2::new(left, top), heading.clone(), style::CONTENT);
        ui.painter().galley(Pos2::new(left, top + heading.size().y + 6.0), description, style::MUTED);
        // Foundation Toggle Large #1021: 44x24 track; Medium knob; checked checkmark.
        let rect = Rect::from_min_size(Pos2::new(left + width - 44.0, top), Vec2::new(44.0, 24.0));
        let response = ui.interact(rect, ui.id().with("reduced-motion"), Sense::click());
        if response.clicked() {
            response.request_focus();
            self.reduced_motion = !self.reduced_motion;
            self.apply(ui.ctx());
        }
        response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), self.reduced_motion, "Reduce motion"));
        let track = match self.reduced_motion { true => style::TEXT, false => style::BORDER };
        ui.painter().rect_filled(rect, 12, track);
        if response.hovered() || response.is_pointer_button_down_on() {
            ui.painter().rect_filled(rect, 12, match response.is_pointer_button_down_on() { true => style::STATE_PRESS, false => style::STATE_HOVER });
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
        let knob_color = match self.reduced_motion { true => egui::Color32::from_rgb(32, 34, 39), false => style::TEXT };
        ui.painter().circle_filled(knob, 10.0, knob_color);
        if self.reduced_motion {
            style::icon(ui.painter(), Rect::from_center_size(knob, Vec2::splat(16.0)), "check", style::TEXT);
        }
        if response.has_focus() {
            ui.painter().rect_stroke(rect.expand(2.0), 14, Stroke::new(1.0, style::CONTENT), egui::StrokeKind::Outside);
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
}
