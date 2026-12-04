use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

use crate::account::{Result, RobloxSession, agent};

pub(crate) const BASE: &str = "https://avatar.roblox.com";

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AssetType {
    pub id: u32,
    #[serde(default)]
    pub name: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Asset {
    pub id: u64,
    pub name: String,
    pub asset_type: AssetType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<Value>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Avatar {
    pub player_avatar_type: String,
    #[serde(alias = "scale")]
    pub scales: BTreeMap<String, f64>,
    pub body_color3s: BTreeMap<String, String>,
    pub assets: Vec<Asset>,
}

impl Avatar {
    pub fn wearing(&self, id: u64) -> bool { self.assets.iter().any(|asset| asset.id == id) }

    pub fn toggle(&mut self, asset: &Asset, rules: &Rules) -> Result<()> {
        if self.wearing(asset.id) {
            self.assets.retain(|current| current.id != asset.id);
            return Ok(());
        }
        let limit = rules.wearable_asset_types.iter().find(|rule| rule.id == asset.asset_type.id)
            .map(|rule| rule.max_number).unwrap_or(1);
        if limit == 0 {
            return Err("This item cannot be worn as an avatar asset. View it on Roblox instead.".into());
        }
        let same_slot = |current: &Asset| {
            current.asset_type.id == asset.asset_type.id
                || ([17, 79].contains(&current.asset_type.id) && [17, 79].contains(&asset.asset_type.id))
        };
        if limit == 1 { self.assets.retain(|current| !same_slot(current)); }
        if self.assets.iter().filter(|current| same_slot(current)).count() >= limit {
            return Err(format!("This category allows {limit} items. Remove an equipped item first."));
        }
        let mut asset = asset.clone();
        if (64..=72).contains(&asset.asset_type.id) && asset.meta.is_none() {
            let order = self.assets.iter().filter_map(|item| item.meta.as_ref()?.get("order")?.as_u64()).max().unwrap_or(0) + 1;
            asset.meta = Some(json!({"order": order, "puffiness": 0.0}));
        }
        self.assets.push(asset);
        Ok(())
    }

    pub fn wearing_body(&self) -> Value {
        json!({ "assets": self.assets.iter().map(|asset| {
            let mut value = json!({"id": asset.id});
            if let Some(meta) = &asset.meta { value["meta"] = meta.clone(); }
            value
        }).collect::<Vec<_>>() })
    }

    pub fn render_body(&self, thumbnail_type: &str) -> Value {
        json!({
            "thumbnailConfig": {"thumbnailId": 3, "thumbnailType": thumbnail_type, "size": "420x420"},
            "avatarDefinition": {
                "assets": self.wearing_body()["assets"],
                "bodyColors": self.body_color3s.iter().map(|(key, value)| (
                    key.strip_suffix('3').unwrap_or(key).to_owned(), value.clone(),
                )).collect::<BTreeMap<_, _>>(),
                "scales": self.scales,
                "playerAvatarType": {"playerAvatarType": self.player_avatar_type},
            },
        })
    }

    pub fn outfit_body(&self, name: &str) -> Value {
        json!({
            "name": name.trim(), "playerAvatarType": self.player_avatar_type,
            "bodyColor3s": self.body_color3s, "scale": self.scales,
            "outfitType": "Avatar",
            "assets": self.wearing_body()["assets"],
        })
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WearableRule {
    pub id: u32,
    pub name: String,
    pub max_number: usize,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct ScaleRule {
    pub min: f64,
    pub max: f64,
    pub increment: f64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PaletteColor {
    pub hex_color: String,
    pub name: String,
}

impl PaletteColor {
    pub fn color(&self) -> egui::Color32 {
        let value = u32::from_str_radix(self.hex_color.trim_start_matches('#'), 16).unwrap_or(0);
        egui::Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
pub(crate) struct Refinement {
    pub position: BTreeMap<String, f64>,
    pub rotation: BTreeMap<String, f64>,
    pub scale: BTreeMap<String, f64>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Rules {
    pub player_avatar_types: Vec<String>,
    pub scales: BTreeMap<String, ScaleRule>,
    pub wearable_asset_types: Vec<WearableRule>,
    pub body_colors_palette: Vec<PaletteColor>,
    #[serde(default)]
    pub accessory_refinement_lower_bounds: BTreeMap<String, Refinement>,
    #[serde(default)]
    pub accessory_refinement_upper_bounds: BTreeMap<String, Refinement>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Outfit {
    pub id: u64,
    pub name: String,
}

#[derive(Clone, Debug)]
pub(crate) struct InventoryPage {
    pub assets: Vec<Asset>,
    pub cursor: Option<String>,
}

pub(crate) fn public_json<T: serde::de::DeserializeOwned>(url: &str) -> Result<T> {
    public_request(url, None)
}

pub(crate) fn public_post_json<T: serde::de::DeserializeOwned>(url: &str, body: &Value) -> Result<T> {
    public_request(url, Some(body))
}

fn public_request<T: serde::de::DeserializeOwned>(url: &str, body: Option<&Value>) -> Result<T> {
    let mut token = None;
    for attempt in 0..=1 {
        let started = std::time::Instant::now();
        let (method, response) = match body {
            Some(body) => {
                let request = agent().post(url);
                let request = match &token {
                    Some(token) => request.header("X-CSRF-TOKEN", token),
                    None => request,
                };
                ("POST", request.send_json(body))
            }
            None => ("GET", agent().get(url).call()),
        };
        let mut response = response.map_err(|_| {
            crate::diagnostics::event("network", &format!("{method} {} transport failure", crate::diagnostics::endpoint(url)));
            "Could not reach Roblox.".to_string()
        })?;
        let status = response.status().as_u16();
        crate::diagnostics::http(method, url, status, started.elapsed());
        if response.headers().contains_key("rblx-challenge-id") {
            return Err("Roblox requires additional verification. Complete it on roblox.com, then retry this action.".into());
        }
        let fresh = response.headers().get("x-csrf-token").and_then(|value| value.to_str().ok()).map(str::to_owned);
        if body.is_some() && status == 403 && attempt == 0 && fresh.as_ref().is_some_and(|token| !token.is_empty()) {
            token = fresh;
            continue;
        }
        if !response.status().is_success() {
            return Err(format!("Roblox returned HTTP {status}."));
        }
        let bytes = response.body_mut().with_config().limit(8 * 1024 * 1024).read_to_vec()
            .map_err(|_| "Could not read Roblox's response.".to_string())?;
        return crate::diagnostics::json(&bytes, url);
    }
    Err("Roblox refused the request verification token.".into())
}

pub(crate) fn avatar(session: &RobloxSession) -> Result<Avatar> {
    session.get(&format!("{BASE}/v2/avatar/avatar"))
}

pub(crate) fn outfits(session: &RobloxSession, user: u64) -> Result<Vec<Outfit>> {
    let mut result = Vec::new();
    let mut token = String::new();
    for _ in 0..100 {
        let mut url = url::Url::parse(&format!("{BASE}/v2/avatar/users/{user}/outfits")).unwrap();
        url.query_pairs_mut().append_pair("itemsPerPage", "50").append_pair("isEditable", "true")
            .append_pair("outfitType", "Avatar").append_pair("paginationToken", &token);
        let value: Value = session.get(url.as_str())?;
        let rows = value.get("data").and_then(Value::as_array).ok_or("Roblox returned invalid outfit data.")?;
        for row in rows {
            if row.get("outfitType").and_then(Value::as_str).is_some_and(|kind| kind != "Avatar") { continue }
            result.push(crate::diagnostics::decode(row.clone(), &format!("{BASE}/v2/avatar/users/{user}/outfits"))?);
        }
        token = value.get("paginationToken").and_then(Value::as_str).ok_or("Roblox returned no outfit pagination token.")?.to_owned();
        if token.is_empty() { return Ok(result) }
    }
    Err("Roblox returned too many outfit pages. Please refresh.".into())
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Emote {
    pub asset_id: u64,
    #[serde(skip_serializing)]
    pub asset_name: String,
    pub position: u8,
}

pub(crate) fn emotes(session: &RobloxSession) -> Result<Vec<Emote>> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Definition { avatar_configurations: Configuration }
    #[derive(Deserialize)]
    struct Configuration { emotes: Vec<Emote> }
    let definition: Definition = session.get(&format!("{BASE}/v4/avatar?selectionTypes=3"))?;
    let mut emotes = definition.avatar_configurations.emotes;
    let mut positions = std::collections::HashSet::new();
    if emotes.iter().any(|emote| emote.asset_id == 0 || !(1..=8).contains(&emote.position) || !positions.insert(emote.position)) {
        return Err("Roblox returned invalid emote slots.".into());
    }
    emotes.sort_by_key(|emote| emote.position);
    Ok(emotes)
}

#[derive(Deserialize)]
struct EmoteUpdate {
    success: bool,
    validation: Option<EmoteValidation>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EmoteValidation { invalid_emotes: Vec<Value> }
impl EmoteUpdate {
    fn accepted(self) -> Result<()> {
        if !self.success || self.validation.is_some_and(|validation| !validation.invalid_emotes.is_empty()) {
            return Err("Roblox did not accept this emote configuration. Reload and try again.".into());
        }
        Ok(())
    }
}

pub(crate) fn save_emotes(session: &RobloxSession, emotes: &[Emote]) -> Result<()> {
    let response: Value = session.patch(&format!("{BASE}/v4/avatar"), &json!({
        "updateTypes": ["UpdateEmotes"],
        "avatarDefinition": {"updateAvatarConfig": {"emoteRequestModels": emotes}},
    }))?;
    crate::diagnostics::decode::<EmoteUpdate>(response, &format!("{BASE}/v4/avatar"))?.accepted()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InventoryResponse {
    data: Vec<InventoryAsset>,
    next_page_cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InventoryAsset {
    asset_id: std::num::NonZeroU64,
    asset_name: String,
}

pub(crate) fn inventory(session: &RobloxSession, type_id: u32, type_name: &str, cursor: Option<&str>) -> Result<InventoryPage> {
    let mut url = url::Url::parse(&format!("https://inventory.roblox.com/v2/users/{}/inventory/{type_id}", session.profile.id)).unwrap();
    url.query_pairs_mut().append_pair("limit", "50").append_pair("sortOrder", "Desc");
    if let Some(cursor) = cursor { url.query_pairs_mut().append_pair("cursor", cursor); }
    let page: InventoryResponse = session.get(url.as_str())?;
    let assets = page.data.into_iter().map(|asset| Asset {
        id: asset.asset_id.get(), name: asset.asset_name,
        asset_type: AssetType { id: type_id, name: type_name.into() }, meta: None,
    }).collect();
    Ok(InventoryPage { assets, cursor: page.next_page_cursor.filter(|cursor| !cursor.is_empty()) })
}

#[derive(Clone, Debug)]
pub(crate) enum Mutation {
    Apply { before: Avatar, after: Avatar },
    WearOutfit(u64),
    Create { name: String, avatar: Avatar },
    Rename { id: u64, name: String },
    Update { id: u64, name: String, avatar: Avatar },
    Delete(u64),
    Redraw,
}

pub(crate) fn mutate(session: &RobloxSession, mutation: &Mutation) -> Result<()> {
    let post = |path: &str, body: Value| session.post(&format!("{BASE}{path}"), &body).map(|_| ());
    match mutation {
        Mutation::Apply { before, after } => {
            if before.player_avatar_type != after.player_avatar_type {
                post("/v1/avatar/set-player-avatar-type", json!({"playerAvatarType": after.player_avatar_type}))?;
            }
            if before.scales != after.scales { post("/v1/avatar/set-scales", json!(after.scales))?; }
            if before.body_color3s != after.body_color3s { post("/v2/avatar/set-body-colors", json!(after.body_color3s))?; }
            if before.assets != after.assets { post("/v2/avatar/set-wearing-assets", after.wearing_body())?; }
            Ok(())
        }
        Mutation::WearOutfit(id) => {
            let before = avatar(session)?;
            let after: Avatar = session.get(&format!("{BASE}/v3/outfits/{id}/details"))?;
            mutate(session, &Mutation::Apply { before, after })
        }
        Mutation::Create { name, avatar } => post("/v3/outfits/create", avatar.outfit_body(name)),
        Mutation::Rename { id, name } => session.patch(&format!("{BASE}/v3/outfits/{id}"), &json!({"name": name.trim()})).map(|_| ()),
        Mutation::Update { id, name, avatar } => session.patch(&format!("{BASE}/v3/outfits/{id}"), &avatar.outfit_body(name)).map(|_| ()),
        Mutation::Delete(id) => post(&format!("/v1/outfits/{id}/delete"), json!({})),
        Mutation::Redraw => post("/v1/avatar/redraw-thumbnail", json!({})),
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(crate) enum ImageKey { Avatar(u64), Asset(u64), Outfit(u64), Bundle(u64) }

pub(crate) fn thumbnails(keys: &[ImageKey]) -> Result<Vec<(ImageKey, egui::ColorImage)>> {
    thumbnail_images(keys, 150)
}

pub(crate) fn thumbnail_images(keys: &[ImageKey], catalog_size: u16) -> Result<Vec<(ImageKey, egui::ColorImage)>> {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Thumbnail { target_id: u64, state: String, image_url: Option<String> }
    #[derive(serde::Deserialize)]
    struct Thumbnails { data: Vec<Thumbnail> }

    let mut result = Vec::new();
    for kind in 0..4 {
        let selected: Vec<_> = keys.iter().copied().filter(|key| matches!((kind, key),
            (0, ImageKey::Avatar(_)) | (1, ImageKey::Asset(_)) | (2, ImageKey::Outfit(_)) | (3, ImageKey::Bundle(_)))).collect();
        for chunk in selected.chunks(50) {
            let started = std::time::Instant::now();
            let mut pending: Vec<_> = chunk.iter().map(|key| match key {
                ImageKey::Avatar(id) | ImageKey::Asset(id) | ImageKey::Outfit(id) | ImageKey::Bundle(id) => *id,
            }).collect();
            while !pending.is_empty() {
                let ids = pending.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
                let endpoint = match kind {
                    0 => format!("users/avatar?userIds={ids}&size=720x720"),
                    1 => format!("assets?assetIds={ids}&size={catalog_size}x{catalog_size}"),
                    2 => format!("users/outfits?userOutfitIds={ids}&size=420x420"),
                    _ => format!("bundles/thumbnails?bundleIds={ids}&size={catalog_size}x{catalog_size}"),
                };
                let page: Thumbnails = public_json(&format!("https://thumbnails.roblox.com/v1/{endpoint}&format=Png&isCircular=false"))?;
                pending = page.data.iter().filter(|row| row.state == "Pending").map(|row| row.target_id).collect();
                for batch in page.data.chunks(8) {
                    let images = std::thread::scope(|scope| {
                        let workers: Vec<_> = batch.iter().filter(|row| row.state == "Completed").filter_map(|row| {
                            let url = row.image_url.as_deref()?;
                            let key = match kind {
                                0 => ImageKey::Avatar(row.target_id), 1 => ImageKey::Asset(row.target_id),
                                2 => ImageKey::Outfit(row.target_id), _ => ImageKey::Bundle(row.target_id),
                            };
                            Some(scope.spawn(move || crate::assets::image(url).map(|image| (key, image))))
                        }).collect();
                        workers.into_iter().filter_map(|worker| worker.join().unwrap().ok()).collect::<Vec<_>>()
                    });
                    result.extend(images);
                }
                if started.elapsed() >= std::time::Duration::from_secs(30) { break; }
                if !pending.is_empty() { std::thread::sleep(std::time::Duration::from_secs(1)); }
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn owned_inventory_reads_asset_name_and_rejects_missing_identity_at_ingress() {
        let page: InventoryResponse = serde_json::from_value(json!({"data":[{
            "assetId":3576686446_u64,"assetName":"Hello","name":"Wrong field"
        }],"nextPageCursor":"next"})).unwrap();
        assert_eq!(page.data[0].asset_id.get(), 3576686446);
        assert_eq!(page.data[0].asset_name, "Hello");
        assert_eq!(page.next_page_cursor.as_deref(), Some("next"));
        for row in [json!({"assetId":0,"assetName":"Invalid"}), json!({"assetId":12,"name":"Wrong field"})] {
            assert!(serde_json::from_value::<InventoryResponse>(json!({"data":[row]})).is_err());
        }
    }

    #[test]
    fn emote_configurations_serialize_only_slots_and_reject_service_rejections() {
        let emote: Emote = serde_json::from_value(json!({"assetId":3576686446_u64,"assetName":"Hello","position":1})).unwrap();
        assert_eq!(json!([emote]), json!([{"assetId":3576686446_u64,"position":1}]));
        for value in [json!({"success":true,"validation":null}), json!({"success":true,"validation":{"invalidEmotes":[]}})] {
            assert!(serde_json::from_value::<EmoteUpdate>(value).unwrap().accepted().is_ok());
        }
        for value in [json!({"success":false,"validation":null}), json!({"success":true,"validation":{"invalidEmotes":[{"assetId":3576686446_u64,"position":1,"error":"not owned"}]}})] {
            assert!(serde_json::from_value::<EmoteUpdate>(value).unwrap().accepted().is_err());
        }
        assert!(serde_json::from_value::<EmoteUpdate>(json!({"validation":null})).is_err());
    }

    #[test]
    fn draft_render_requests_keep_the_actual_body_assets_and_accessory_metadata_without_applying_them() {
        let (mut avatar, _) = fixture();
        avatar.scales.insert("height".into(), 0.95);
        for kind in ["3d", "2d"] {
            let request = avatar.render_body(kind);
            assert_eq!(request["thumbnailConfig"], json!({"thumbnailId":3, "thumbnailType":kind, "size":"420x420"}));
            assert_eq!(request["avatarDefinition"]["playerAvatarType"], json!({"playerAvatarType":"R15"}));
            assert_eq!(request["avatarDefinition"]["bodyColors"]["headColor"], "A3A2A5");
            assert_eq!(request["avatarDefinition"]["bodyColors"].as_object().unwrap().len(), 6);
            assert!(request["avatarDefinition"]["bodyColors"].get("headColor3").is_none());
            assert_eq!(request["avatarDefinition"]["scales"]["height"], 0.95);
            assert_eq!(request["avatarDefinition"]["assets"], avatar.wearing_body()["assets"]);
            assert_eq!(request["avatarDefinition"]["assets"][0]["meta"], json!({"order":2,"puffiness":0.3}));
            assert!(request["avatarDefinition"]["assets"][0].get("name").is_none());
            assert!(request["avatarDefinition"].get("userId").is_none());
        }
    }

    pub fn fixture() -> (Avatar, Rules) {
        let avatar = serde_json::from_value(json!({
            "playerAvatarType":"R15", "scales":{"height":1.0,"width":0.9,"head":1.0,"depth":1.0,"proportion":0.0,"bodyType":0.0},
            "bodyColor3s":{"headColor3":"A3A2A5","torsoColor3":"0D69AC","leftArmColor3":"A3A2A5","rightArmColor3":"A3A2A5","leftLegColor3":"6E99CA","rightLegColor3":"6E99CA"},
            "assets":[{"id":10,"name":"Original hair","assetType":{"id":41,"name":"HairAccessory"},"meta":{"order":2,"puffiness":0.3}}]
        })).unwrap();
        let rules = serde_json::from_value(json!({
            "playerAvatarTypes":["R6","R15"],"scales":{"height":{"min":0.9,"max":1.05,"increment":0.01}},
            "wearableAssetTypes":[{"id":41,"name":"Hair","maxNumber":1},{"id":8,"name":"Hat","maxNumber":3},{"id":61,"name":"Emote","maxNumber":0}],
            "bodyColorsPalette":[{"brickColorId":194,"hexColor":"#A3A2A5","name":"Medium stone grey"}]
        })).unwrap();
        (avatar, rules)
    }

    #[test]
    fn draft_replaces_exclusive_slots_and_preserves_layer_metadata() {
        let (mut avatar, rules) = fixture();
        assert_eq!(avatar.wearing_body()["assets"][0]["meta"]["puffiness"], 0.3);
        let hair = Asset { id: 11, name: "New hair".into(), asset_type: AssetType { id: 41, name: "Hair".into() }, meta: None };
        avatar.toggle(&hair, &rules).unwrap();
        assert!(!avatar.wearing(10));
        assert!(avatar.wearing(11));
        avatar.toggle(&hair, &rules).unwrap();
        assert!(avatar.assets.is_empty());
        assert_eq!(avatar.outfit_body("  My outfit  ")["name"], "My outfit");
    }

    #[test]
    fn draft_enforces_server_wear_limits() {
        let (mut avatar, rules) = fixture();
        for id in 1..=3 {
            avatar.toggle(&Asset { id, name: "Hat".into(), asset_type: AssetType { id: 8, name: "Hat".into() }, meta: None }, &rules).unwrap();
        }
        assert!(avatar.toggle(&Asset { id: 4, name: "Fourth hat".into(), asset_type: AssetType { id: 8, name: "Hat".into() }, meta: None }, &rules).is_err());
        assert!(avatar.toggle(&Asset { id: 5, name: "Emote".into(), asset_type: AssetType { id: 61, name: "Emote".into() }, meta: None }, &rules).is_err());
    }
    #[test]
    fn layered_items_get_required_metadata_and_outfits_round_trip() {
        let (mut avatar, rules) = fixture();
        let jacket = Asset { id: 99, name: "Jacket".into(), asset_type: AssetType { id: 67, name: "Jacket".into() }, meta: None };
        avatar.toggle(&jacket, &rules).unwrap();
        let body = avatar.outfit_body("  Test  ");
        assert_eq!(body["assets"][1]["meta"]["order"], 3);
        assert_eq!(body["assets"][1]["meta"]["puffiness"], 0.0);
        assert_eq!(body["outfitType"], "Avatar");
        let restored: Avatar = serde_json::from_value(serde_json::json!({
            "playerAvatarType":body["playerAvatarType"], "scale":body["scale"],
            "bodyColor3s":body["bodyColor3s"], "assets":avatar.assets,
        })).unwrap();
        assert_eq!(avatar, restored);
    }

    #[test]
    #[ignore = "read-only Roblox network smoke test"]
    fn live_public_avatar_contract() {
        let rules: Rules = public_json(&format!("{BASE}/v1/avatar-rules")).unwrap();
        assert!(rules.scales.contains_key("height"));
        assert!(rules.accessory_refinement_lower_bounds.contains_key("Hat"));
        let avatar: Avatar = public_json(&format!("{BASE}/v2/avatar/users/156/avatar")).unwrap();
        assert!(!avatar.assets.is_empty());
        let images = thumbnails(&[ImageKey::Avatar(156)]).unwrap();
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].1.size, [720, 720]);
        let outfits: Value = public_json(&format!("{BASE}/v2/avatar/users/156/outfits?itemsPerPage=50&isEditable=true&outfitType=Avatar")).unwrap();
        assert!(outfits["paginationToken"].is_string());
        assert!(!outfits["data"].as_array().unwrap().is_empty());
        assert_eq!(avatar.body_color3s.len(), 6);
        let id = outfits["data"][0]["id"].as_u64().unwrap();
        let outfit: Avatar = public_json(&format!("{BASE}/v3/outfits/{id}/details")).unwrap();
        assert_eq!(outfit.body_color3s.len(), 6);
    }
}
