use super::*;

fn frame(editor: &mut AvatarEditor, ctx: &egui::Context, width: f32) -> String {
    let mut output = ctx.run_ui(egui::RawInput {
        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(width, 2200.0))),
        ..Default::default()
    }, |ui| {
        egui::CentralPanel::default().show(ui, |ui| editor.show(ui));
    });
    output.textures_delta.clear();
    output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
        _ => None,
    }).collect::<Vec<_>>().join("\n")
}

#[test]
fn wardrobe_body_and_characters_render_responsively_without_mutating_read_only_data() {
    for width in [480.0, 800.0, 1440.0] {
        let ctx = egui::Context::default();
        style::install(&ctx);
        let mut editor = AvatarEditor::new(true);
        let (avatar, rules) = crate::avatar_api::tests::fixture();
        editor.avatar = Some(avatar.clone());
        editor.draft = Some(avatar.clone());
        editor.rules = Some(rules);
        for (category, tab, expected) in [
            (Category::Wearing, BodyTab::Shape, "Original hair"),
            (Category::Clothing, BodyTab::Shape, "No items to show"),
            (Category::Accessories, BodyTab::Shape, "No items to show"),
            (Category::Body, BodyTab::Shape, "Avatar type"),
            (Category::Body, BodyTab::Skin, "Skin tone"),
            (Category::Body, BodyTab::Parts, "Classic Heads"),
            (Category::Animations, BodyTab::Shape, "No items to show"),
            (Category::Characters, BodyTab::Shape, "Saved characters"),
        ] {
            editor.category = category;
            editor.body_tab = tab;
            frame(&mut editor, &ctx, width);
            let text = frame(&mut editor, &ctx, width);
            assert!(text.contains(expected), "width {width}, category {category:?}: missing {expected}");
            for unwanted in ["Public avatar preview", "changes are saved only", "image shows your saved avatar", "Wear a saved character,", "Emote-wheel slot", "Adjustments stay in your draft"] {
                assert!(!text.contains(unwanted), "Unexpected UI disclaimer: {unwanted}");
            }
            assert!(!editor.can_edit());
            assert_eq!(editor.draft.as_ref(), Some(&avatar));
        }
    }
}

#[test]
fn stale_events_cannot_restore_previous_account_data_and_inventory_pages_merge() {
    let ctx = egui::Context::default();
    let mut editor = AvatarEditor::new(true);
    editor.generation = 3;
    let (avatar, _) = crate::avatar_api::tests::fixture();
    editor.tx.send((2, Event::Avatar(Ok(avatar.clone())))).unwrap();
    editor.poll(&ctx, None);
    assert!(editor.draft.is_none());
    let assets = avatar.assets.clone();
    editor.tx.send((3, Event::Inventory(41, Ok(InventoryPage { assets: assets.clone(), cursor: Some("next".into()) })))).unwrap();
    editor.poll(&ctx, None);
    assert_eq!(editor.inventory[&41].cursor.as_deref(), Some("next"));
    editor.tx.send((3, Event::Inventory(41, Ok(InventoryPage { assets, cursor: None })))).unwrap();
    editor.poll(&ctx, None);
    assert_eq!(editor.inventory[&41].assets.len(), 1);
    assert_eq!(editor.inventory[&41].cursor, None);
    editor.tx.send((3, Event::Mutated(Ok(()), Err("read failed".into()), Ok(Vec::new()), false))).unwrap();
    editor.poll(&ctx, None);
    assert!(editor.avatar.is_none());
    assert!(!editor.can_edit());
    assert!(editor.error.as_ref().unwrap().contains("verify"));
}

#[test]
fn saving_characters_or_a_partial_failure_preserves_the_draft() {
    let ctx = egui::Context::default();
    let mut editor = AvatarEditor::new(true);
    let (avatar, _) = crate::avatar_api::tests::fixture();
    let mut draft = avatar.clone();
    draft.scales.insert("height".into(), 0.95);
    editor.avatar = Some(avatar.clone());
    editor.draft = Some(draft.clone());
    editor.tx.send((0, Event::Mutated(Ok(()), Ok(avatar.clone()), Ok(Vec::new()), true))).unwrap();
    editor.poll(&ctx, None);
    assert_eq!(editor.draft.as_ref(), Some(&draft));
    assert!(editor.dirty());
    editor.tx.send((0, Event::Mutated(Err("asset rejected".into()), Ok(avatar), Ok(Vec::new()), false))).unwrap();
    editor.poll(&ctx, None);
    assert_eq!(editor.draft.as_ref(), Some(&draft));
    assert!(editor.error.is_some());
    editor.tx.send((0, Event::Mutated(Ok(()), Ok(draft), Ok(Vec::new()), false))).unwrap();
    editor.poll(&ctx, None);
    assert!(!editor.dirty());
    assert!(editor.error.is_none());
}

#[test]
fn profile_switch_avatar_opens_characters_without_discarding_the_own_draft() {
    let mut editor = AvatarEditor::new(true);
    let (avatar, rules) = crate::avatar_api::tests::fixture();
    let mut draft = avatar.clone();
    draft.scales.insert("height".into(), 0.95);
    editor.user_id = Some(7);
    editor.avatar = Some(avatar.clone());
    editor.draft = Some(draft.clone());
    editor.rules = Some(rules);
    editor.generation = 9;
    editor.search = "previous filter".into();
    editor.asset_type = 41;
    editor.open_characters();
    assert_eq!(editor.category, Category::Characters);
    assert!(editor.search.is_empty());
    assert_eq!(editor.asset_type, 0);
    assert_eq!(editor.user_id, Some(7));
    assert_eq!(editor.generation, 9);
    assert_eq!(editor.avatar.as_ref(), Some(&avatar));
    assert_eq!(editor.draft.as_ref(), Some(&draft));
    assert!(editor.dirty() && editor.rules.is_some());
}

#[test]
fn own_local_changes_preview_the_draft_but_foreign_avatars_and_discard_never_reuse_it() {
    let ctx = egui::Context::default();
    let session = crate::profile::tests::test_session();
    let (avatar, rules) = crate::avatar_api::tests::fixture();
    let mut editor = AvatarEditor::new(true);
    editor.user_id = Some(session.profile.id);
    editor.session = Some(session.clone());
    editor.avatar = Some(avatar.clone());
    editor.draft = Some(avatar.clone());
    editor.rules = Some(rules.clone());
    editor.poll(&ctx, Some(session.clone()));
    assert!(!editor.viewer.previewing());
    editor.draft.as_mut().unwrap().assets.clear();
    editor.poll(&ctx, Some(session.clone()));
    assert!(editor.viewer.previewing());
    assert_eq!(editor.avatar.as_ref(), Some(&avatar));
    assert!(editor.dirty() && !editor.saving);
    let mut foreign = AvatarEditor::new(true);
    foreign.user_id = Some(8);
    foreign.avatar = Some(avatar.clone());
    foreign.draft = editor.draft.clone();
    foreign.rules = Some(rules);
    foreign.poll(&ctx, Some(session.clone()));
    assert!(!foreign.viewer.previewing());
    assert!(editor.viewer.previewing());
    editor.draft = editor.avatar.clone();
    editor.poll(&ctx, Some(session));
    assert!(!editor.viewer.previewing() && !editor.dirty() && !editor.saving);
    editor.sync_session(&ctx, None);
    editor.poll(&ctx, None);
    assert!(editor.draft.is_none() && !editor.viewer.previewing());
}

#[test]
fn profile_emotes_keep_clothing_drafts_and_only_accept_confirmed_slot_readback() {
    let ctx = egui::Context::default();
    style::install(&ctx);
    let mut editor = AvatarEditor::new(true);
    let session = crate::profile::tests::test_session();
    editor.sync_session(&ctx, Some(session.clone()));
    let (avatar, rules) = crate::avatar_api::tests::fixture();
    editor.avatar = Some(avatar.clone());
    editor.draft = Some(avatar);
    editor.draft.as_mut().unwrap().assets.clear();
    editor.rules = Some(rules);
    let clothing = editor.draft.clone();
    let original = vec![api::Emote { asset_id: 3576686446, asset_name: "Hello".into(), position: 1 }];
    editor.emote_requested = true;
    editor.tx.send((editor.generation, Event::Emotes(Ok(original.clone())))).unwrap();
    editor.poll(&ctx, Some(session.clone()));
    editor.search = "old filter".into();
    let generation = editor.generation;
    editor.open_emotes();
    assert_eq!(editor.category, Category::Emotes);
    assert_eq!(editor.asset_type, 61);
    assert!(editor.search.is_empty());
    assert_eq!(editor.generation, generation);
    assert_eq!(editor.draft, clothing);
    for width in [480.0, 700.0, 1440.0] {
        frame(&mut editor, &ctx, width);
        let text = frame(&mut editor, &ctx, width);
        assert!(text.contains("Edit Emotes") && text.contains("Slot 1") && text.contains("Slot 8"));
    }
    editor.emote_draft.as_mut().unwrap().clear();
    editor.saving = true;
    editor.tx.send((generation, Event::EmotesSaved(Err("not accepted".into()), Ok(original.clone())))).unwrap();
    editor.poll(&ctx, Some(session.clone()));
    assert!(editor.emote_draft.as_ref().unwrap().is_empty());
    assert_eq!(editor.emotes, Some(original.clone()));
    assert!(editor.status.is_none() && editor.emote_error.is_some());
    editor.tx.send((generation, Event::EmotesSaved(Ok(()), Ok(original.clone())))).unwrap();
    editor.poll(&ctx, Some(session.clone()));
    assert!(editor.status.is_none() && editor.emote_error.as_ref().unwrap().contains("not confirmed"));
    editor.tx.send((generation, Event::EmotesSaved(Ok(()), Ok(Vec::new())))).unwrap();
    editor.poll(&ctx, Some(session.clone()));
    assert_eq!(editor.status.as_deref(), Some("Emotes updated."));
    assert!(editor.emotes.as_ref().unwrap().is_empty());
    assert_eq!(editor.emotes, editor.emote_draft);
    assert_eq!(editor.draft, clothing);
    editor.tx.send((generation, Event::EmotesSaved(Ok(()), Err("read failed".into())))).unwrap();
    editor.poll(&ctx, Some(session.clone()));
    assert!(editor.emotes.is_none() && !editor.can_edit_emotes() && editor.status.is_none());
    assert!(editor.emote_draft.as_ref().unwrap().is_empty());
    editor.sync_session(&ctx, Some(crate::profile::tests::test_session()));
    editor.tx.send((generation, Event::Emotes(Ok(original.clone())))).unwrap();
    editor.tx.send((generation, Event::EmotesSaved(Ok(()), Ok(original)))).unwrap();
    editor.poll(&ctx, Some(session));
    assert!(editor.emotes.is_none() && editor.emote_draft.is_none() && editor.status.is_none());
    assert_eq!(editor.category, Category::Wearing);
}

#[test]
fn emote_slot_pointer_edits_and_discard_do_not_wear_emotes_or_discard_clothing() {
    fn click(editor: &mut AvatarEditor, ctx: &egui::Context, label: &str) {
        let draw = |editor: &mut AvatarEditor, events| {
            ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1440.0, 2200.0))),
                events, ..Default::default()
            }, |ui| { egui::CentralPanel::default().show(ui, |ui| editor.show(ui)); })
        };
        let mut output = draw(editor, Vec::new());
        let position = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == label => Some(text.pos + text.galley.size() * 0.5),
            _ => None,
        }).unwrap_or_else(|| panic!("Missing actual emote control: {label}"));
        output.textures_delta.clear();
        for pressed in [true, false] {
            let mut output = draw(editor, vec![egui::Event::PointerMoved(position), egui::Event::PointerButton {
                pos: position, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
            }]);
            output.textures_delta.clear();
        }
    }
    let ctx = egui::Context::default();
    style::install(&ctx);
    let mut editor = AvatarEditor::new(true);
    editor.session = Some(crate::profile::tests::test_session());
    let (avatar, rules) = crate::avatar_api::tests::fixture();
    editor.avatar = Some(avatar.clone());
    editor.draft = Some(avatar);
    editor.draft.as_mut().unwrap().assets.clear();
    editor.rules = Some(rules);
    let clothing = editor.draft.clone();
    editor.received_emotes(Ok(vec![api::Emote { asset_id: 3576686446, asset_name: "Hello".into(), position: 1 }]));
    editor.emote_requested = true;
    editor.inventory.insert(61, InventoryPage { assets: vec![api::Asset {
        id: 3576968026, name: "Shrug".into(), asset_type: api::AssetType { id: 61, name: "Emote".into() }, meta: None,
    }], cursor: None });
    editor.open_emotes();
    frame(&mut editor, &ctx, 1440.0);
    click(&mut editor, &ctx, "Remove emote");
    assert!(editor.emote_draft.as_ref().unwrap().is_empty() && editor.emotes_dirty());
    click(&mut editor, &ctx, "Slot 8 · Empty");
    click(&mut editor, &ctx, "Shrug");
    assert_eq!(editor.emote_draft.as_ref().unwrap()[0].position, 8);
    assert_eq!(editor.emote_draft.as_ref().unwrap()[0].asset_id, 3576968026);
    assert_eq!(editor.draft, clothing);
    assert!(!editor.saving && editor.error.is_none());
    click(&mut editor, &ctx, "Discard emote changes");
    assert!(!editor.emotes_dirty() && editor.emotes == editor.emote_draft);
    assert_eq!(editor.draft, clothing);
    editor.received_emotes(Ok(vec![api::Emote { asset_id: 3576686446, asset_name: "Renamed emote".into(), position: 1 }]));
    assert!(!editor.emotes_dirty());
    assert_eq!(editor.emote_draft.as_ref().unwrap()[0].asset_name, "Renamed emote");
}

#[test]
fn emote_reload_keeps_the_known_slots_and_owned_items_in_place() {
    let ctx = egui::Context::default();
    style::install(&ctx);
    let mut editor = AvatarEditor::new(true);
    editor.session = Some(crate::profile::tests::test_session());
    editor.received_emotes(Ok(Vec::new()));
    editor.emote_requested = true;
    editor.open_emotes();
    editor.inventory.insert(61, InventoryPage { assets: vec![api::Asset {
        id: 3576686446, name: "Hello".into(), asset_type: api::AssetType { id: 61, name: "Emote".into() }, meta: None,
    }], cursor: None });
    let positions: Vec<_> = [false, true].into_iter().map(|loading| {
        editor.emote_loading = loading;
        let mut output = ctx.run_ui(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1440.0, 2200.0))), ..Default::default()
        }, |ui| { egui::CentralPanel::default().show(ui, |ui| editor.show(ui)); });
        output.textures_delta.clear();
        ["Slot 8 · Empty", "Hello"].map(|label| output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == label => Some(text.pos.y),
            _ => None,
        }))
    }).collect();
    assert_eq!(positions[0], positions[1]);
    assert!(positions[1].iter().all(Option::is_some));
}
