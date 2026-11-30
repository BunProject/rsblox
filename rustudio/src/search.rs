use std::collections::HashMap;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use egui::{Align2, FontId, Pos2, Rect, Sense, Vec2};
use serde::Deserialize;

use crate::account::{Result, RobloxSession};
use crate::avatar_api::public_json;
use crate::catalog::Identifier;
use crate::style::icon;
#[cfg(test)]
use crate::style::TEXT;

const AUTOCOMPLETE: &str = "https://apis.roblox.com/games-autocomplete/v1/get-suggestion/";
const INPUT: &str = "experience-search";

#[derive(Debug, Deserialize)]
#[serde(try_from = "RawEntry")]
struct Entry {
    text: String,
    universe: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawEntry {
    #[serde(rename = "type")]
    kind: u8,
    search_query: Option<String>,
    canonical_title: Option<String>,
    universe_id: Option<Identifier>,
}

impl TryFrom<RawEntry> for Entry {
    type Error = &'static str;

    fn try_from(raw: RawEntry) -> std::result::Result<Self, Self::Error> {
        match (raw.kind, raw.search_query, raw.canonical_title, raw.universe_id) {
            (1, Some(text), _, _) => Ok(Self { text: text.to_lowercase(), universe: None }),
            (0, _, Some(text), Some(id)) => Ok(Self { text, universe: Some(id.text()) }),
            _ => Err("Invalid autocomplete entry type or missing query/title/experience ID"),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Response {
    prefix: String,
    #[serde(rename = "algorithmName")]
    _algorithm_name: String,
    entries: Vec<Entry>,
}

enum Event {
    Suggestions(Result<Response>),
    Image(String, egui::ColorImage),
}

pub(crate) enum Action {
    Confirm(String),
    Cancel,
}

#[derive(Default)]
pub(crate) struct Suggestions {
    open: bool,
    prefix: String,
    due: Option<Instant>,
    entries: Vec<Entry>,
    images: HashMap<String, egui::TextureHandle>,
    selected: Option<usize>,
    receiver: Option<mpsc::Receiver<Event>>,
}


impl Suggestions {
    #[cfg(not(target_os = "android"))]
    pub fn is_open(&self) -> bool { self.open }

    pub fn close(&mut self) {
        *self = Self::default();
    }

    fn update(&mut self, ctx: &egui::Context, draft: &str, offline: bool, session: Option<Arc<RobloxSession>>) {
        if self.prefix != draft && draft.len() <= 35 {
            self.prefix = draft.to_owned();
            if draft.is_empty() {
                self.entries.clear();
                self.images.clear();
            }
            self.selected = None;
            self.receiver = None;
            self.due = (!offline && !draft.is_empty()).then(|| Instant::now() + Duration::from_millis(200));
        }
        if let Some(due) = self.due {
            ctx.request_repaint_after(due.saturating_duration_since(Instant::now()));
            if Instant::now() >= due {
                self.due = None;
                let (tx, rx) = mpsc::channel();
                self.receiver = Some(rx);
                let prefix = self.prefix.clone();
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    let result = fetch(&prefix, session.as_deref());
                    let ids = result.as_ref().map(|response| response.entries.iter().filter_map(|entry| entry.universe.clone()).collect::<Vec<_>>()).unwrap_or_default();
                    if tx.send(Event::Suggestions(result)).is_err() { return; }
                    ctx.request_repaint();
                    if ids.is_empty() { return; }
                    #[derive(Deserialize)]
                    struct Thumbnails { data: Vec<Thumbnail> }
                    #[derive(Deserialize)]
                    #[serde(rename_all = "camelCase")]
                    struct Thumbnail { target_id: u64, state: String, image_url: Option<String> }
                    let mut url = url::Url::parse("https://thumbnails.roblox.com/v1/games/icons").unwrap();
                    url.query_pairs_mut().append_pair("universeIds", &ids.join(","))
                        .append_pair("size", "150x150").append_pair("format", "Png").append_pair("isCircular", "false");
                    if let Ok(thumbnails) = public_json::<Thumbnails>(url.as_str()) {
                        for row in thumbnails.data {
                            if row.state != "Completed" { continue; }
                            if let Some(url) = row.image_url && let Ok(image) = crate::assets::image(&url) {
                                if tx.send(Event::Image(row.target_id.to_string(), image)).is_err() { return; }
                                ctx.request_repaint();
                            }
                        }
                    }
                });
            }
        }
        if let Some(receiver) = &self.receiver {
            for event in receiver.try_iter() {
                match event {
                    Event::Suggestions(Ok(response)) => {
                        self.selected = None;
                        self.entries = response.entries;
                        self.images.clear();
                    },
                    Event::Suggestions(Err(_)) => {
                        self.selected = None;
                        self.entries.clear();
                        self.images.clear();
                    },
                    Event::Image(id, image) => { self.images.insert(id, ctx.load_texture("search-suggestion", image, Default::default())); },
                }
            }
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, draft: &mut String, width: f32, offline: bool, session: Option<Arc<RobloxSession>>) -> Option<Action> {
        let input_id = egui::Id::new(INPUT);
        let mut action = None;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 36.0), Sense::hover());
        let cancel_width = match self.open {
            true => ui.painter().layout_no_wrap("Cancel".into(), FontId::proportional(20.16), crate::style::colors(ui.ctx()).text).size().x + 21.0,
            false => 0.0,
        };
        let bar = Rect::from_min_max(rect.min, rect.max - Vec2::new(cancel_width, 0.0));
        ui.painter().rect_filled(bar, 8, crate::style::colors(ui.ctx()).hover);
        let search_icon = Rect::from_center_size(Pos2::new(bar.left() + 21.0, bar.center().y), Vec2::splat(24.0));
        icon(ui.painter(), search_icon, "search", crate::style::colors(ui.ctx()).text);
        let focus_requested = ui.interact(search_icon, input_id.with("icon"), Sense::click()).clicked()
            || ui.input_mut(|input| input.consume_key(egui::Modifiers::CTRL, egui::Key::K));
        let previous_selected = self.selected;
        if self.open && ui.memory(|memory| memory.has_focus(input_id)) && !self.entries.is_empty() {
            if ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)) {
                self.selected = Some(self.selected.map_or(0, |index| (index + 1).min(self.entries.len() - 1)));
            }
            if ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)) {
                self.selected = self.selected.and_then(|index| index.checked_sub(1));
            }
        }
        let input = Rect::from_min_max(Pos2::new(bar.left() + 42.0, bar.top() + 3.0),
            Pos2::new(bar.right() - match draft.is_empty() { true => 9.0, false => 28.0 }, bar.bottom() - 3.0));
        let response = ui.scope_builder(egui::UiBuilder::new().max_rect(input), |ui| {
            ui.visuals_mut().weak_text_color = Some(crate::style::colors(ui.ctx()).text);
            ui.put(input, egui::TextEdit::singleline(draft).id(input_id)
                .hint_text(egui::RichText::new("Search experiences").font(FontId::proportional(20.16)))
                .text_color(crate::style::colors(ui.ctx()).text).font(FontId::proportional(20.16))
                .margin(egui::Margin::ZERO).frame(egui::Frame::NONE))
        }).inner;
        if focus_requested { response.request_focus(); }
        if response.gained_focus() || focus_requested { self.open = true; }
        if response.changed() { self.selected = None; }
        if (response.has_focus() || response.lost_focus()) && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
            action = Some(Action::Confirm(self.selected.map_or_else(|| draft.clone(), |index| self.entries[index].text.clone())));
        }
        if !draft.is_empty() {
            let clear = Rect::from_center_size(Pos2::new(bar.right() - 14.0, bar.center().y), Vec2::splat(28.0));
            let response = ui.interact(clear, input_id.with("clear"), Sense::click()).on_hover_text("Clear");
            icon(ui.painter(), Rect::from_center_size(clear.center(), Vec2::splat(16.0)), "clear", crate::style::colors(ui.ctx()).text);
            if response.clicked() {
                draft.clear();
                ui.memory_mut(|memory| memory.request_focus(input_id));
                self.open = true;
            }
        }
        if cancel_width > 0.0 {
            let cancel = Rect::from_min_max(Pos2::new(bar.right() + 7.0, rect.top()), rect.max);
            let response = ui.interact(cancel, input_id.with("cancel"), Sense::click());
            ui.painter().text(cancel.center(), Align2::CENTER_CENTER, "Cancel", FontId::proportional(20.16), crate::style::colors(ui.ctx()).text);
            if response.clicked() { action = Some(Action::Cancel); }
        }
        if self.open { self.update(ui.ctx(), draft, offline, session); }
        let mut picker = Rect::NOTHING;
        if self.open && !self.entries.is_empty() {
            let popup = egui::Area::new(input_id.with("suggestions")).order(egui::Order::Foreground)
                .default_size(Vec2::new(bar.width(), ui.ctx().content_rect().bottom() - bar.bottom()))
                .fixed_pos(bar.left_bottom()).show(ui.ctx(), |ui| {
                    egui::Frame::new().fill(crate::style::colors(ui.ctx()).background).show(ui, |ui| {
                        ui.set_width(bar.width());
                        ui.spacing_mut().item_spacing.y = 0.0;
                        egui::ScrollArea::vertical().max_height((ui.ctx().content_rect().bottom() - bar.bottom()).max(0.0)).show(ui, |ui| {
                            for (index, entry) in self.entries.iter().enumerate() {
                                let text = ui.painter().layout(entry.text.clone(), FontId::proportional(20.16), crate::style::colors(ui.ctx()).text, (bar.width() - 112.0).max(1.0));
                                let height = (text.size().y + match entry.universe.is_some() { true => 36.0, false => 16.0 })
                                    .max(match entry.universe.is_some() { true => 64.0, false => 56.0 });
                                let (row, response) = ui.allocate_exact_size(Vec2::new(bar.width(), height), Sense::click());
                                if self.selected != previous_selected && self.selected == Some(index) { response.scroll_to_me(Some(egui::Align::Center)); }
                                let state = match (response.is_pointer_button_down_on(), response.hovered() || response.has_focus() || self.selected == Some(index)) {
                                    (true, _) => crate::style::colors(ui.ctx()).state_press,
                                    (false, true) => crate::style::colors(ui.ctx()).state_hover,
                                    _ => egui::Color32::TRANSPARENT,
                                };
                                ui.painter().rect_filled(row, 0, state);
                                icon(ui.painter(), Rect::from_center_size(Pos2::new(row.left() + 21.0, row.center().y), Vec2::splat(24.0)), "search", crate::style::colors(ui.ctx()).muted);
                                let text_height = text.size().y;
                                let top = row.center().y - (text_height + match entry.universe.is_some() { true => 20.12, false => 0.0 }) * 0.5;
                                ui.painter().galley(Pos2::new(row.left() + 42.0, top), text, crate::style::colors(ui.ctx()).text);
                                if let Some(id) = &entry.universe {
                                    ui.painter().text(Pos2::new(row.left() + 42.0, top + text_height + 5.0), Align2::LEFT_TOP, "Game", FontId::proportional(15.12), crate::style::colors(ui.ctx()).muted);
                                    let image_rect = Rect::from_center_size(Pos2::new(row.right() - 35.0, row.center().y), Vec2::splat(36.0));
                                    if let Some(image) = self.images.get(id) {
                                        ui.painter().image(image.id(), image_rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), egui::Color32::WHITE);
                                    }
                                }
                                if response.clicked() { action = Some(Action::Confirm(entry.text.clone())); }
                            }
                        });
                    });
                });
            picker = popup.response.rect;
        }
        if self.open && ui.input(|input| input.pointer.any_pressed())
            && ui.input(|input| input.pointer.interact_pos()).is_some_and(|point| !rect.contains(point) && !picker.contains(point)) {
            self.close();
        }
        if action.is_some() {
            self.close();
            ui.memory_mut(|memory| memory.surrender_focus(input_id));
        }
        action
    }
}

fn fetch(prefix: &str, session: Option<&RobloxSession>) -> Result<Response> {
    let mut url = url::Url::parse(AUTOCOMPLETE).unwrap();
    url.path_segments_mut().unwrap().pop_if_empty().push(prefix);
    let response: Response = match session {
        Some(session) => session.get(url.as_str()),
        None => public_json(url.as_str()),
    }?;
    if response.prefix != prefix { return Err("Roblox returned suggestions for a different search prefix.".into()); }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(key: egui::Key) -> egui::Event {
        egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }
    }

    fn frame(suggestions: &mut Suggestions, ctx: &egui::Context, draft: &mut String, events: Vec<egui::Event>) -> (Option<Action>, egui::FullOutput) {
        let mut action = None;
        let mut output = ctx.run_ui(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(700.0, 500.0))), events, ..Default::default()
        }, |ui| {
            action = suggestions.show(ui, draft, 400.0, true, None);
        });
        output.textures_delta.clear();
        (action, output)
    }

    fn entries() -> Vec<Entry> {
        serde_json::from_value(serde_json::json!([
            {"type":1,"searchQuery":"Blox Fruits","universeId":0,"canonicalTitle":null},
            {"type":0,"searchQuery":null,"universeId":"994732206","canonicalTitle":"Blox Fruits"}
        ])).unwrap()
    }

    #[test]
    fn empty_field_uses_the_same_source_font_and_color_as_entered_text() {
        let ctx = egui::Context::default();
        crate::style::install(&ctx);
        let mut suggestions = Suggestions::default();
        let mut draft = String::new();
        let (_, output) = frame(&mut suggestions, &ctx, &mut draft, vec![]);
        let placeholder = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "Search experiences" => Some(text),
            _ => None,
        }).unwrap();
        assert_eq!(placeholder.galley.job.sections[0].format.font_id.size, 20.16);
        assert_eq!(placeholder.galley.job.sections[0].format.color, TEXT);
        assert_ne!(ctx.global_style().visuals.weak_text_color, Some(TEXT));
    }

    #[test]
    fn original_numeric_entry_types_lowercase_only_keywords_and_require_their_fields() {
        let entries = entries();
        assert_eq!(entries[0].text, "blox fruits");
        assert!(entries[0].universe.is_none());
        assert_eq!(entries[1].text, "Blox Fruits");
        assert_eq!(entries[1].universe.as_deref(), Some("994732206"));
        let numeric: Entry = serde_json::from_value(serde_json::json!({"type":0,"universeId":994732206_u64,"canonicalTitle":"Blox Fruits"})).unwrap();
        assert_eq!(numeric.universe, entries[1].universe);
        for invalid in [serde_json::json!({"type":1}), serde_json::json!({"type":0,"canonicalTitle":"Missing ID"})] {
            assert!(serde_json::from_value::<Entry>(invalid).is_err());
        }
    }

    #[test]
    fn real_arrow_and_enter_events_select_a_suggestion_without_changing_the_draft() {
        let ctx = egui::Context::default();
        crate::style::install(&ctx);
        let mut draft = "blox".to_owned();
        let mut suggestions = Suggestions { open: true, prefix: draft.clone(), entries: entries(), ..Default::default() };
        frame(&mut suggestions, &ctx, &mut draft, vec![]);
        ctx.memory_mut(|memory| memory.request_focus(egui::Id::new(INPUT)));
        frame(&mut suggestions, &ctx, &mut draft, vec![]);
        frame(&mut suggestions, &ctx, &mut draft, vec![key(egui::Key::ArrowDown)]);
        assert_eq!(suggestions.selected, Some(0));
        assert_eq!(draft, "blox");
        let (action, _) = frame(&mut suggestions, &ctx, &mut draft, vec![key(egui::Key::Enter)]);
        assert!(matches!(action, Some(Action::Confirm(query)) if query == "blox fruits"));
        assert!(!suggestions.open);
        assert!(!ctx.memory(|memory| memory.has_focus(egui::Id::new(INPUT))));
    }

    #[test]
    fn real_pointer_selects_rich_title_and_cancel_does_not_submit() {
        let ctx = egui::Context::default();
        crate::style::install(&ctx);
        let mut draft = "blox".to_owned();
        let mut suggestions = Suggestions { open: true, prefix: draft.clone(), entries: entries(), ..Default::default() };
        frame(&mut suggestions, &ctx, &mut draft, vec![]);
        let (_, output) = frame(&mut suggestions, &ctx, &mut draft, vec![]);
        let point = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "Blox Fruits" => Some(text.pos + text.galley.size() * 0.5),
            _ => None,
        }).unwrap();
        let mut action = None;
        for pressed in [true, false] {
            (action, _) = frame(&mut suggestions, &ctx, &mut draft, vec![egui::Event::PointerMoved(point), egui::Event::PointerButton {
                pos: point, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
            }]);
        }
        assert!(matches!(action, Some(Action::Confirm(ref query)) if query == "Blox Fruits"));
        assert_eq!(draft, "blox");
        suggestions.open = true;
        let (_, output) = frame(&mut suggestions, &ctx, &mut draft, vec![]);
        let cancel = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "Cancel" => Some(text.pos + text.galley.size() * 0.5),
            _ => None,
        }).unwrap();
        for pressed in [true, false] {
            (action, _) = frame(&mut suggestions, &ctx, &mut draft, vec![egui::Event::PointerMoved(cancel), egui::Event::PointerButton {
                pos: cancel, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
            }]);
        }
        assert!(matches!(action, Some(Action::Cancel)));
        assert!(!suggestions.open);
        assert_eq!(draft, "blox");
        let (_, output) = frame(&mut suggestions, &ctx, &mut draft, vec![]);
        let clear = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if matches!(text.galley.text(), "\u{f133}" | "\u{ea6a}") => Some(text.pos + text.galley.size() * 0.5),
            _ => None,
        }).unwrap();
        for pressed in [true, false] {
            frame(&mut suggestions, &ctx, &mut draft, vec![egui::Event::PointerMoved(clear), egui::Event::PointerButton {
                pos: clear, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
            }]);
        }
        assert!(draft.is_empty());
        assert!(suggestions.open);
        assert!(ctx.memory(|memory| memory.has_focus(egui::Id::new(INPUT))));
    }

    #[test]
    fn query_changes_and_close_drop_previous_receivers_before_consuming_results() {
        let ctx = egui::Context::default();
        let (tx, rx) = mpsc::channel();
        let mut suggestions = Suggestions { open: true, prefix: "old".into(), receiver: Some(rx), ..Default::default() };
        tx.send(Event::Suggestions(Ok(Response { prefix: "old".into(), _algorithm_name: "algorithm".into(), entries: entries() }))).unwrap();
        suggestions.update(&ctx, "new", true, None);
        assert!(suggestions.entries.is_empty());
        assert!(suggestions.receiver.is_none());
        assert!(tx.send(Event::Suggestions(Err("late result".into()))).is_err());
        let (tx, rx) = mpsc::channel();
        suggestions.receiver = Some(rx);
        suggestions.close();
        assert!(tx.send(Event::Suggestions(Err("old account".into()))).is_err());
        assert!(suggestions.prefix.is_empty());
        let (tx, rx) = mpsc::channel();
        suggestions.prefix = "new".into();
        suggestions.entries = entries();
        suggestions.selected = Some(1);
        suggestions.receiver = Some(rx);
        tx.send(Event::Suggestions(Ok(Response { prefix: "new".into(), _algorithm_name: "algorithm".into(), entries: Vec::new() }))).unwrap();
        suggestions.update(&ctx, "new", true, None);
        assert!(suggestions.entries.is_empty());
        assert!(suggestions.selected.is_none());
        suggestions.entries = entries();
        suggestions.update(&ctx, &"x".repeat(36), false, None);
        assert_eq!(suggestions.prefix, "new");
        assert_eq!(suggestions.entries.len(), 2);
        assert!(suggestions.due.is_none());
        suggestions.update(&ctx, &"x".repeat(35), true, None);
        assert_eq!(suggestions.prefix.len(), 35);
    }

    #[test]
    #[ignore = "Requests real Roblox autocomplete suggestions"]
    fn live_legacy_autocomplete_contract() {
        let response = fetch("blox", None).unwrap();
        assert_eq!(response.prefix, "blox");
        assert!(!response.entries.is_empty());
        assert!(response.entries.iter().any(|entry| entry.text == "blox fruits"));
    }
}
