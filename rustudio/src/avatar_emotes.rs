use super::*;

impl AvatarEditor {
    pub(super) fn can_edit_emotes(&self) -> bool {
        self.session.is_some() && self.emotes.is_some() && self.emote_draft.is_some() && !self.emote_loading && !self.loading && !self.saving
    }

    pub(super) fn emotes_dirty(&self) -> bool {
        serde_json::json!(self.emotes) != serde_json::json!(self.emote_draft)
    }

    fn load_emotes(&mut self, ctx: &egui::Context) {
        let Some(session) = self.session.clone() else { return };
        if self.offline || self.emote_requested || self.saving { return }
        self.emote_requested = true;
        self.emote_loading = true;
        self.emote_error = None;
        let (tx, generation, ctx) = (self.tx.clone(), self.generation, ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send((generation, Event::Emotes(api::emotes(&session))));
            ctx.request_repaint();
        });
    }

    pub(super) fn received_emotes(&mut self, result: Result<Vec<api::Emote>>) {
        self.emote_loading = false;
        match result {
            Ok(emotes) => {
                if self.emote_draft.is_none() { self.emote_draft = Some(emotes.clone()); }
                for draft in self.emote_draft.as_mut().unwrap() {
                    if let Some(current) = emotes.iter().find(|current| current.asset_id == draft.asset_id) { draft.asset_name = current.asset_name.clone(); }
                }
                self.emotes = Some(emotes);
                self.emote_error = None;
            }
            Err(error) => self.emote_error = Some(error),
        }
    }

    fn save_emotes(&mut self, ctx: &egui::Context) {
        if self.offline || !self.can_edit_emotes() || !self.emotes_dirty() { return }
        let session = self.session.clone().unwrap();
        let emotes = self.emote_draft.clone().unwrap();
        self.saving = true;
        self.status = Some("Saving emotes…".into());
        self.emote_error = None;
        let (tx, generation, ctx) = (self.tx.clone(), self.generation, ctx.clone());
        std::thread::spawn(move || {
            let result = api::save_emotes(&session, &emotes);
            let current = api::emotes(&session);
            let _ = tx.send((generation, Event::EmotesSaved(result, current)));
            ctx.request_repaint();
        });
    }

    pub(super) fn saved_emotes(&mut self, result: Result<()>, current: Result<Vec<api::Emote>>) {
        self.saving = false;
        self.status = None;
        let current = match current {
            Ok(current) => current,
            Err(error) => {
                self.emotes = None;
                self.emote_error = Some(format!("Could not verify the saved emotes: {error} Reload emotes before saving again."));
                return;
            }
        };
        self.emotes = Some(current.clone());
        if let Err(error) = result {
            self.emote_error = Some(error);
            return;
        }
        if serde_json::json!(current) != serde_json::json!(self.emote_draft) {
            self.emote_error = Some("Roblox has not confirmed this emote configuration. Reload emotes and try again.".into());
            return;
        }
        self.emote_draft = Some(current);
        self.emote_error = None;
        self.status = Some("Emotes updated.".into());
    }

    pub(super) fn emote_controls(&mut self, ui: &mut egui::Ui) -> bool {
        let ctx = ui.ctx().clone();
        self.load_emotes(&ctx);
        ui.horizontal(|ui| {
            ui.label(bold("Edit Emotes", 22.0));
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
            if self.emote_loading { egui::Spinner::new().paint_at(ui, rect); }
        });
        if self.session.is_none() {
            ui.label("Log in to edit your emotes.");
            return false;
        }
        if let Some(error) = &self.emote_error { ui.label(RichText::new(error).color(style::colors(ui.ctx()).muted)); }
        if ui.add_enabled(!self.emote_loading && !self.saving && !self.offline, egui::Button::new("Reload emotes")).clicked() {
            self.emote_requested = false;
            self.load_emotes(&ctx);
        }
        let Some(emotes) = self.emote_draft.as_ref() else { return false };
        let enabled = self.can_edit_emotes();
        let width = (ui.available_width() - 12.0) / 2.0;
        egui::Grid::new("emote-slots").num_columns(2).spacing(Vec2::new(12.0, 8.0)).show(ui, |ui| {
            for position in 1..=8 {
                let name = emotes.iter().find(|emote| emote.position == position).map(|emote| emote.asset_name.as_str()).unwrap_or("Empty");
                if ui.add_enabled(!self.saving, egui::Button::new(format!("Slot {position} · {name}")).selected(self.emote_slot == position)
                    .truncate().min_size(Vec2::new(width, 36.0))).on_hover_text(name).clicked() {
                    self.emote_slot = position;
                }
                if position % 2 == 0 { ui.end_row(); }
            }
        });
        ui.add_space(8.0);
        let occupied = emotes.iter().any(|emote| emote.position == self.emote_slot);
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(enabled && occupied, egui::Button::new("Remove emote")).clicked() {
                self.emote_draft.as_mut().unwrap().retain(|emote| emote.position != self.emote_slot);
                self.emote_error = None;
                self.status = None;
            }
            let dirty = self.emotes_dirty();
            if ui.add_enabled(enabled && dirty && !self.offline, egui::Button::new("Save emotes").fill(BLUE)).clicked() { self.save_emotes(&ctx); }
            if ui.add_enabled(enabled && dirty, egui::Button::new("Discard emote changes")).clicked() {
                self.emote_draft = self.emotes.clone();
                self.emote_error = None;
                self.status = None;
            }
        });
        if self.emotes_dirty() { ui.label(RichText::new("Unsaved changes").size(12.0).color(style::colors(ui.ctx()).muted)); }
        ui.add_space(12.0);
        true
    }
}
