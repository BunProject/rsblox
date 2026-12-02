use std::sync::{Arc, mpsc};

use serde::Deserialize;

use crate::account::{Result, RobloxSession};

const LINK_URL: &str = "https://apis.roblox.com/sharelinks/v1/get-or-create-link";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProfileLink {
    short_url: String,
}

fn image(response: serde_json::Value) -> Result<egui::ColorImage> {
    let link: ProfileLink = crate::diagnostics::decode(response, LINK_URL)?;
    let url = url::Url::parse(&link.short_url)
        .map_err(|_| "Roblox returned an invalid profile QR code link.")?;
    if url.scheme() != "https"
        || url.port_or_known_default() != Some(443)
        || !url.username().is_empty()
        || url.password().is_some()
        || !matches!(url.host_str(), Some("www.roblox.com" | "ro.blox.com"))
    {
        return Err("Roblox returned an invalid profile QR code link.".into());
    }
    let qr = qrcodegen::QrCode::encode_text(&link.short_url, qrcodegen::QrCodeEcc::High)
        .map_err(|_| "Roblox returned a profile link that cannot fit in a QR code.")?;
    let side = (qr.size() + 8) as usize;
    let mut image = egui::ColorImage::filled([side, side], egui::Color32::WHITE);
    for y in 0..side {
        for x in 0..side {
            if qr.get_module(x as i32 - 4, y as i32 - 4) {
                image.pixels[y * side + x] = egui::Color32::BLACK;
            }
        }
    }
    Ok(image)
}

pub(crate) struct ProfileQr {
    session: Option<Arc<RobloxSession>>,
    generation: u64,
    requested: bool,
    loading: bool,
    texture: Option<egui::TextureHandle>,
    error: Option<String>,
    tx: mpsc::Sender<(u64, Result<egui::ColorImage>)>,
    rx: mpsc::Receiver<(u64, Result<egui::ColorImage>)>,
}

impl Default for ProfileQr {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            session: None,
            generation: 0,
            requested: false,
            loading: false,
            texture: None,
            error: None,
            tx,
            rx,
        }
    }
}

impl ProfileQr {
    pub fn clear(&mut self) {
        self.generation += 1;
        self.requested = false;
        self.loading = false;
        self.texture = None;
        self.error = None;
    }

    pub fn sync_session(&mut self, session: Option<Arc<RobloxSession>>) {
        if self.session.as_ref().map(Arc::as_ptr) == session.as_ref().map(Arc::as_ptr) {
            return;
        }
        self.clear();
        self.session = session;
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((generation, result)) = self.rx.try_recv() {
            if generation != self.generation {
                continue;
            }
            self.loading = false;
            match result {
                Ok(image) => {
                    self.texture = Some(ctx.load_texture("Profile QR code", image, egui::TextureOptions::NEAREST));
                }
                Err(error) => self.error = Some(error),
            }
        }
    }

    fn request(&mut self, ctx: &egui::Context) {
        self.generation += 1;
        self.requested = true;
        self.loading = true;
        self.error = None;
        let (generation, tx, ctx, session) = (
            self.generation, self.tx.clone(), ctx.clone(), self.session.clone().unwrap(),
        );
        std::thread::spawn(move || {
            let result = session.post(LINK_URL, &serde_json::json!({"linkType":"Profile"})).and_then(image);
            let _ = tx.send((generation, result));
            ctx.request_repaint();
        });
    }

    pub fn show(&mut self, ui: &mut egui::Ui, portrait: Option<&egui::TextureHandle>) -> bool {
        let Some(session) = &self.session else {
            ui.label("Log in to view your QR code.");
            return ui.button("Log In").clicked();
        };
        let names = session.names();
        if !self.requested {
            self.request(ui.ctx());
        }
        ui.vertical_centered(|ui| {
            egui::Frame::new().fill(ui.visuals().faint_bg_color).corner_radius(12).inner_margin(24).show(ui, |ui| {
                ui.set_width(256.0);
                ui.set_min_height(256.0);
                ui.vertical_centered(|ui| {
                    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(200.0), egui::Sense::hover());
                    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Image, ui.is_enabled(), "Your profile QR code"));
                    if let Some(texture) = &self.texture {
                        egui::Image::new(texture).paint_at(ui, rect);
                        if let Some(portrait) = portrait {
                            ui.painter().rect_filled(egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(44.0)), 0, egui::Color32::WHITE);
                            egui::Image::new(portrait).paint_at(ui, egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(40.0)));
                        }
                    }
                    if self.loading {
                        egui::Spinner::new().paint_at(ui, egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(20.0)));
                    }
                    ui.add_space(10.0);
                    ui.add(egui::Label::new(crate::style::bold(&names.display_name, 20.0)).truncate());
                    ui.add(egui::Label::new(format!("@{}", names.name)).truncate());
                });
            });
            ui.add_space(24.0);
            ui.label("Scan to view my profile.");
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
                if ui.add_enabled(!self.loading, egui::Button::new("Retry")).clicked() {
                    self.request(ui.ctx());
                }
            }
        });
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_encodes_only_the_actual_trusted_short_url_with_a_quiet_zone() {
        let qr = image(serde_json::json!({"shortUrl":"https://www.roblox.com/share?code=test&type=Profile"})).unwrap();
        assert_eq!(qr.size[0], qr.size[1]);
        assert!(qr.pixels.contains(&egui::Color32::BLACK));
        for y in 0..qr.height() {
            for x in 0..qr.width() {
                if x < 4 || y < 4 || x >= qr.width() - 4 || y >= qr.height() - 4 {
                    assert_eq!(qr.pixels[y * qr.width() + x], egui::Color32::WHITE);
                }
            }
        }
        for link in [
            "http://www.roblox.com/share", "https://evil.test/share",
            "https://ro.blox.com:444/share", "https://secret@www.roblox.com/share",
        ] {
            let error = image(serde_json::json!({"shortUrl":link})).unwrap_err();
            assert!(!error.contains(link) && !error.contains("secret"));
        }
    }

    #[test]
    fn qr_image_and_avatar_use_reserved_geometry_without_moving_the_names() {
        let ctx = egui::Context::default();
        crate::style::install(&ctx);
        let mut page = ProfileQr::default();
        page.sync_session(Some(crate::profile::tests::test_session()));
        page.requested = true;
        page.loading = true;
        let portrait = ctx.load_texture("Test portrait", egui::ColorImage::filled([40, 40], egui::Color32::GRAY), Default::default());
        let render = |page: &mut ProfileQr| {
            let mut output = ctx.run_ui(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(700.0, 600.0))),
                ..Default::default()
            }, |ui| { page.show(ui, Some(&portrait)); });
            output.textures_delta.clear();
            output
        };
        let loading = render(&mut page);
        let name_position = loading.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "Test" => Some(text.pos),
            _ => None,
        }).unwrap();
        page.tx.send((page.generation, image(serde_json::json!({"shortUrl":"https://ro.blox.com/fixture"})))).unwrap();
        page.poll(&ctx);
        let loaded = render(&mut page);
        for (id, size) in [(page.texture.as_ref().unwrap().id(), 200.0), (portrait.id(), 40.0)] {
            assert!(loaded.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Rect(rect)
                if rect.brush.as_ref().is_some_and(|brush| brush.fill_texture_id == id)
                    && rect.rect.size() == egui::Vec2::splat(size))));
        }
        page.loading = true;
        page.error = Some("Request failed".into());
        for output in [loaded, render(&mut page)] {
            assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text)
                if text.galley.text() == "Test" && text.pos == name_position)));
            assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text)
                if text.galley.text().contains("https://"))));
        }
    }

    #[test]
    fn closed_or_replaced_qr_pages_reject_old_images_and_errors() {
        let ctx = egui::Context::default();
        let mut page = ProfileQr::default();
        page.sync_session(Some(crate::profile::tests::test_session()));
        let generation = page.generation;
        page.clear();
        page.tx.send((generation, image(serde_json::json!({"shortUrl":"https://ro.blox.com/test"})))).unwrap();
        page.tx.send((generation, Err("Old account error".into()))).unwrap();
        page.poll(&ctx);
        assert!(page.texture.is_none() && page.error.is_none() && !page.loading);
        page.tx.send((page.generation, image(serde_json::json!({"shortUrl":"https://ro.blox.com/current"})))).unwrap();
        page.poll(&ctx);
        assert!(page.texture.is_some());
        let generation = page.generation;
        page.sync_session(Some(crate::profile::tests::test_session()));
        assert!(page.texture.is_none());
        page.tx.send((generation, image(serde_json::json!({"shortUrl":"https://ro.blox.com/previous-account"})))).unwrap();
        page.sync_session(None);
        page.poll(&ctx);
        assert!(page.session.is_none() && page.texture.is_none());
        page.clear();
        assert!(page.texture.is_none());
    }
}
