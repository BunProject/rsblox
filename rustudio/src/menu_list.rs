use egui::{FontId, Pos2, Rect, Sense, Stroke, Vec2};
use crate::style;

// Deferred MoreList #2620 / MoreButton #2635-2636, desktop WIDE treatment.
pub(crate) fn show(ui: &mut egui::Ui, id: &str, rows: &[(&str, bool)]) -> Option<usize> {
    let width = (ui.available_width().min(1144.0) - 120.0).max(0.0);
    let left = ui.min_rect().left() + (ui.available_width() - width) / 2.0;
    let mut chosen = None;
    ui.add_space(40.0);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (index, (label, enabled)) in rows.iter().enumerate() {
            let rect = Rect::from_min_size(Pos2::new(left, ui.cursor().top()), Vec2::new(width, 50.0));
            ui.allocate_rect(rect, Sense::hover());
            let last = index + 1 == rows.len();
            let button = Rect::from_min_size(rect.min, Vec2::new(width, match last { true => 50.0, false => 49.0 }));
            ui.add_enabled_ui(*enabled, |ui| {
                let response = ui.interact(button, ui.id().with((id, index)), Sense::click());
                response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), *label));
                if response.is_pointer_button_down_on() { ui.painter().rect_filled(button, 0, style::colors(ui.ctx()).state_press); }
                if response.has_focus() {
                    ui.painter().rect_stroke(button.shrink(1.0), 0, Stroke::new(1.0, style::colors(ui.ctx()).content), egui::StrokeKind::Inside);
                }
                let mut job = egui::text::LayoutJob::simple((*label).into(), FontId::new(20.0, egui::FontFamily::Name("bold".into())), style::colors(ui.ctx()).content, (width - 44.0).max(0.0));
                job.wrap.max_rows = 1;
                job.wrap.break_anywhere = true;
                let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                ui.painter().galley(Pos2::new(button.left() + 20.0, button.center().y - galley.size().y / 2.0), galley, style::colors(ui.ctx()).content);
                style::icon_variant(ui.painter(), Rect::from_center_size(button.right_center() - Vec2::new(17.0, 0.0), Vec2::splat(14.0)), "right", style::colors(ui.ctx()).content, true);
                if response.clicked() {
                    response.request_focus();
                    chosen = Some(index);
                }
                response.on_hover_cursor(egui::CursorIcon::PointingHand);
            });
            if !last {
                ui.painter().rect_filled(Rect::from_min_max(Pos2::new(rect.left() + 20.0, rect.bottom() - 1.0), rect.max), 0,
                    style::colors(ui.ctx()).divider);
            }
        }
    });
    ui.add_space(40.0);
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_rows_truncate_before_the_right_image() {
        let ctx = egui::Context::default();
        crate::style::install(&ctx);
        let mut output = ctx.run_ui(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(250.0, 200.0))),
            ..Default::default()
        }, |ui| {
            ui.set_max_width(250.0);
            show(ui, "long-row", &[("A very long translated settings label", true)]);
        });
        output.textures_delta.clear();
        let text = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "A very long translated settings label" => Some(text),
            _ => None,
        }).unwrap();
        assert!(text.galley.elided);
        assert!(text.galley.job.wrap.break_anywhere);
        assert_eq!(text.galley.rows.len(), 1);
        assert!(text.galley.size().x <= text.galley.job.wrap.max_width);
        let button_width = 250.0 - 120.0;
        assert_eq!(text.galley.job.wrap.max_width, button_width - 20.0 - 10.0 - 14.0);
    }
}
