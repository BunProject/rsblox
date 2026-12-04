use std::collections::BTreeSet;
use std::path::PathBuf;

use rbx_dom_weak::{types::Variant, ustr};
use rustudio_core::doc::Document;
use rustudio_engine::avatar;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::account::{Result, RobloxSession};

const DELIVERY: &str = "https://assetdelivery.roblox.com/v1/assets/batch";
const RESOURCE_LIMIT: u64 = 16 * 1024 * 1024;

pub(super) struct Prepared {
    pub doc: Document,
    pub model: rbx_dom_weak::types::Ref,
    pub emotes: Vec<crate::avatar_api::Emote>,
    pub r15: bool,
}

pub(super) struct Animation {
    pub dom: rbx_dom_weak::WeakDom,
    pub frame_index: usize,
    pub time: f64,
    pub joints: Vec<(String, String, rustudio_core::math::Xform)>,
    pub controls: Vec<(String, String, String, f32)>,
}

impl Animation {
    fn select(dom: rbx_dom_weak::WeakDom, frame_index: Option<f64>) -> Result<Self> {
        use rustudio_core::math::Xform;
        let sequence = dom.descendants().find(|instance| instance.class == "KeyframeSequence")
            .ok_or("This emote's animation could not be loaded.")?;
        let frames: Vec<_> = sequence.children().iter().copied()
            .filter(|id| dom.get_by_ref(*id).unwrap().class == "Keyframe").collect();
        let requested = frame_index.unwrap_or(0.0);
        if frames.is_empty() || !requested.is_finite() || requested.fract() != 0.0 {
            return Err("This emote has an invalid thumbnail keyframe.".into());
        }
        let index = match requested > 0.0 && requested <= frames.len() as f64 {
            true => requested as usize,
            false => frames.len().div_ceil(2),
        };
        let frame = dom.get_by_ref(frames[index - 1]).unwrap();
        let time = number(frame.properties.get(&ustr("Time"))).unwrap_or(0.0);
        if !time.is_finite() || time < 0.0 { return Err("This emote has an invalid keyframe time.".into()); }
        let mut joints = Vec::new();
        let mut controls = Vec::new();
        for instance in dom.descendants_of(frame.referent()) {
            let parent = dom.get_by_ref(instance.parent()).unwrap();
            if instance.class == "Pose" && parent.class == "Pose" {
                let transform = match instance.properties.get(&ustr("CFrame")) {
                    Some(Variant::CFrame(frame)) => Xform::from_cframe(frame),
                    None => Xform { pos: glam::Vec3::ZERO, rot: glam::Mat3::IDENTITY },
                    _ => return Err("This emote has an invalid joint pose.".into()),
                };
                if !transform.pos.is_finite() || !transform.rot.is_finite() {
                    return Err("This emote has an invalid joint pose.".into());
                }
                joints.push((parent.name.clone(), instance.name.clone(), transform));
            }
            if instance.class != "NumberPose" || parent.class != "Folder" { continue; }
            let owner = dom.get_by_ref(parent.parent()).unwrap();
            if owner.class != "Pose" { continue; }
            let value = number(instance.properties.get(&ustr("Value"))).unwrap_or(0.0) as f32;
            if !value.is_finite() { return Err("This emote has an invalid facial pose.".into()); }
            controls.push((owner.name.clone(), parent.name.clone(), instance.name.clone(), value));
        }
        Ok(Self { dom, frame_index: index, time, joints, controls })
    }
}

fn number(value: Option<&Variant>) -> Option<f64> {
    match value {
        Some(Variant::Float64(value)) => Some(*value),
        Some(Variant::Float32(value)) => Some(f64::from(*value)),
        _ => None,
    }
}

fn download(address: &str, limit: u64) -> Result<Vec<u8>> {
    let address = url::Url::parse(address).map_err(|_| "Roblox returned an invalid avatar resource address.")?;
    if address.scheme() != "https" || address.port_or_known_default() != Some(443)
        || !address.username().is_empty() || address.password().is_some()
        || !address.host_str().is_some_and(|host| host.ends_with(".rbxcdn.com") || host == "contentdelivery.roblox.com") {
        return Err("Refused an avatar resource outside Roblox's HTTPS delivery service.".into());
    }
    let started = std::time::Instant::now();
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    let mut response = AGENT.get_or_init(crate::account::agent).get(address.as_str()).call()
        .map_err(|_| format!("Could not download the avatar resource from {}.", address.host_str().unwrap()))?;
    crate::diagnostics::http("GET", address.as_str(), response.status().as_u16(), started.elapsed());
    if !response.status().is_success() {
        return Err(format!("Avatar resource download returned HTTP {}.", response.status().as_u16()));
    }
    response.body_mut().with_config().limit(limit).read_to_vec()
        .map_err(|_| "Could not read the avatar resource.".into())
}

fn deliver(session: &RobloxSession, requests: Vec<Value>) -> Result<Vec<Vec<u8>>> {
    if requests.is_empty() { return Ok(Vec::new()); }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Location { request_id: String, location: Option<String> }
    let locations: Vec<Location> = crate::diagnostics::decode(session.post(DELIVERY, &json!(requests))?, DELIVERY)?;
    if locations.len() != requests.len() || locations.iter().zip(&requests).any(|(result, request)| request["requestId"].as_str() != Some(&result.request_id)) {
        return Err("Roblox returned an incomplete avatar resource list.".into());
    }
    let mut downloaded = Vec::with_capacity(locations.len());
    let mut total = 0;
    for location in locations {
        let bytes = download(&location.location.ok_or("Roblox could not deliver this avatar resource.")?, RESOURCE_LIMIT)?;
        total += bytes.len();
        if total > 96 * 1024 * 1024 { return Err("This avatar exceeds the resource memory limit.".into()); }
        downloaded.push(bytes);
    }
    Ok(downloaded)
}

fn versioned(session: &RobloxSession, id: u64, version: u64) -> Result<Vec<u8>> {
    let location: Value = session.get(&format!("https://assetdelivery.roblox.com/v2/assetId/{id}/version/{version}"))?;
    download(location.pointer("/locations/0/location").and_then(Value::as_str)
        .ok_or("Roblox could not deliver this avatar resource version.")?, RESOURCE_LIMIT)
}

fn resources() -> Result<PathBuf> {
    if let Some(root) = rustudio_core::default_scripts::studio_dir() { return Ok(root); }
    if std::env::var_os("RUSTUDIO_STUDIO_DIR").is_some() {
        return Err("The configured avatar resource folder is unavailable.".into());
    }
    let root = rustudio_core::paths::data().join("rustudio/studio");
    if root.exists() { return Err("The avatar resource folder is incomplete.".into()); }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Version { client_version_upload: String }
    let version: Version = crate::avatar_api::public_json("https://clientsettingscdn.roblox.com/v2/client-version/WindowsStudio64")?;
    let Some(hash) = version.client_version_upload.strip_prefix("version-") else {
        return Err("Roblox returned an invalid avatar resource version.".into());
    };
    if hash.len() != 16 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("Roblox returned an invalid avatar resource version.".into());
    }
    std::fs::create_dir_all(root.parent().unwrap()).map_err(|_| "Could not create the avatar resource folder.")?;
    let stage = tempfile::Builder::new().prefix("photo-resources-").tempdir_in(root.parent().unwrap())
        .map_err(|_| "Could not create the avatar resource folder.")?;
    for (package, prefix, target) in [
        ("content-avatar.zip", "", "content/avatar"),
        ("extracontent-scripts.zip", "PlayerScripts/", "ExtraContent/scripts"),
    ] {
        let bytes = download(&format!("https://setup.rbxcdn.com/{}-{package}", version.client_version_upload), 64 * 1024 * 1024)?;
        unpack(&bytes, stage.path(), prefix, target)?;
    }
    if !stage.path().join("ExtraContent/scripts/PlayerScripts").is_dir() || !stage.path().join("content/avatar/characterR15DynamicHeadV2.rbxm").is_file() {
        return Err("Roblox returned an incomplete avatar resource package.".into());
    }
    std::fs::rename(stage.path(), &root).map_err(|_| "Could not install the avatar resources.")?;
    Ok(root)
}

fn unpack(bytes: &[u8], root: &std::path::Path, prefix: &str, target: &str) -> Result<()> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|_| "Could not open the avatar resource package.")?;
    let mut extracted = 0;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|_| "Could not read the avatar resource package.")?;
        let name = entry.name().replace('\\', "/");
        if name.is_empty() || name == "/" || name.ends_with('/') || !name.starts_with(prefix) { continue; }
        if name.starts_with('/') || name.split('/').any(|part| {
            part == ".." || part == "." || part.ends_with(['.', ' ']) || part.contains(':')
        }) || entry.size() > RESOURCE_LIMIT {
            return Err("Roblox returned an invalid avatar resource package.".into());
        }
        extracted += entry.size();
        if extracted > 64 * 1024 * 1024 { return Err("The avatar resource package exceeds the size limit.".into()); }
        let output = root.join(target).join(name);
        std::fs::create_dir_all(output.parent().unwrap()).map_err(|_| "Could not create the avatar resource folder.")?;
        let mut output = std::fs::File::create(output).map_err(|_| "Could not save the avatar resource.")?;
        let expected = entry.size();
        let count = std::io::copy(&mut std::io::Read::take(&mut entry, expected + 1), &mut output)
            .map_err(|_| "Could not save the avatar resource.")?;
        if count != expected { return Err("Roblox returned an invalid avatar resource package.".into()); }
    }
    Ok(())
}

fn model(bytes: &[u8]) -> Result<rbx_dom_weak::WeakDom> {
    let mut dom = Document::decode(bytes).map_err(|_| "Could not decode the avatar model.")?;
    if dom.descendants().count() > 30_000 { return Err("The avatar model exceeds the instance limit.".into()); }
    let scripts: Vec<_> = dom.descendants().filter(|instance| rustudio_core::doc::is_a(&instance.class, "LuaSourceContainer")).map(|instance| instance.referent()).collect();
    for script in scripts { if dom.get_by_ref(script).is_some() { dom.destroy(script); } }
    Ok(dom)
}

pub(super) fn prepare(session: &RobloxSession) -> Result<Prepared> {
    let root = resources()?;
    let definition: Value = session.get("https://avatar.roblox.com/v2/avatar/avatar")?;
    let typed: crate::avatar_api::Avatar = crate::diagnostics::decode(definition.clone(), "https://avatar.roblox.com/v2/avatar/avatar")?;
    if typed.assets.len() > 100 { return Err("This avatar exceeds the resource limit.".into()); }
    if !matches!(typed.player_avatar_type.as_str(), "R6" | "R15") {
        return Err("This avatar's rig type is not supported for photos.".into());
    }
    let mut info = avatar::info_from_json(session.profile.id, &definition);
    let assets = std::mem::take(&mut info.assets);
    let mut look = avatar::look_from_info(&std::sync::Arc::new(std::sync::Mutex::new(None)), session.profile.id, &info, &mut |_| {})?;
    let requests = assets.iter().map(|asset| {
        let mut request = json!({"assetId":asset.id,"requestId":asset.id.to_string()});
        if look.r15 && matches!(asset.type_name.as_str(), "Head" | "DynamicHead") { request["assetFormat"] = json!("avatar_meshpart_head"); }
        request
    }).collect();
    let delivered = deliver(session, requests)?;
    for (asset, bytes) in assets.iter().zip(delivered) {
        let dom = model(&bytes)?;
        let content = |class: &str, property: &str| {
            let instance = dom.descendants().find(|instance| instance.class == class).ok_or("An avatar resource has no expected model.")?;
            [property.to_owned(), format!("{property}Content")].into_iter().find_map(|key| {
                rustudio_core::doc::content_string(instance.properties.get(&ustr(&key)).cloned())
            }).ok_or_else(|| "An avatar resource has no content reference.".to_string())
        };
        let bytes = {
            let mut output = Vec::new();
            rbx_binary::to_writer(&mut output, &dom, dom.root().children()).map_err(|_| "Could not prepare the avatar model.")?;
            output
        };
        match asset.type_name.as_str() {
            "Shirt" => look.shirt = Some(content("Shirt", "ShirtTemplate")?),
            "Pants" => look.pants = Some(content("Pants", "PantsTemplate")?),
            "TShirt" => look.tshirt = Some(content("ShirtGraphic", "Graphic")?),
            "Face" => look.face = Some(content("Decal", "Texture")?),
            "Head" | "DynamicHead" => {
                look.head = Some(bytes);
                look.head_id = Some(asset.id);
            }
            "Torso" | "LeftArm" | "RightArm" | "LeftLeg" | "RightLeg" => {
                look.body_parts.push(bytes);
                look.body_part_ids.push((asset.type_name.clone(), asset.id));
            }
            kind if avatar::is_animation_pack(kind) => look.animations.push((asset.type_name.clone(), asset.id, bytes)),
            kind if kind == "Hat" || kind.ends_with("Accessory") => {
                look.accessories.push(bytes);
                look.accessory_ids.push((asset.type_name.clone(), asset.id));
            }
            _ => return Err("This avatar contains an unsupported photo resource.".into()),
        }
    }
    let mut doc = Document::new_place();
    let workspace = doc.workspace().unwrap();
    for child in doc.dom.get_by_ref(workspace).unwrap().children().to_vec() { doc.dom.destroy(child); }
    let path = match look.r15 { true => "characterR15DynamicHeadV2.rbxm", false => "character.rbxm" };
    let mut authored = model(&std::fs::read(root.join("content/avatar").join(path)).map_err(|_| "Could not read the avatar rig.")?)?;
    let model = authored.descendants().find(|instance| instance.class == "Model").ok_or("The avatar rig has no character model.")?.referent();
    authored.transfer(model, &mut doc.dom, workspace);
    for part in doc.dom.get_by_ref(model).unwrap().children().to_vec() {
        let instance = doc.dom.get_by_ref_mut(part).unwrap();
        let color = match instance.name.as_str() {
            "Head" => Some(look.colors.head),
            "Torso" | "UpperTorso" | "LowerTorso" => Some(look.colors.torso),
            name if name.starts_with("Left") && (name.contains("Arm") || name.ends_with("Hand")) => Some(look.colors.left_arm),
            name if name.starts_with("Right") && (name.contains("Arm") || name.ends_with("Hand")) => Some(look.colors.right_arm),
            name if name.starts_with("Left") && (name.contains("Leg") || name.ends_with("Foot")) => Some(look.colors.left_leg),
            name if name.starts_with("Right") && (name.contains("Leg") || name.ends_with("Foot")) => Some(look.colors.right_leg),
            _ => None,
        };
        if let Some([r, g, b]) = color { instance.properties.insert(ustr("Color"), Variant::Color3uint8(rbx_dom_weak::types::Color3uint8::new(r, g, b))); }
    }
    avatar::dress(&mut doc, model, &look);
    let mut references = BTreeSet::new();
    for instance in doc.dom.descendants_of(model) {
        for (key, value) in &instance.properties {
            if !matches!(value, Variant::Content(_) | Variant::ContentId(_)) && !matches!(key.as_str(), "MeshId" | "TextureId" | "TextureID" | "ShirtTemplate" | "PantsTemplate" | "Graphic" | "Texture") { continue; }
            let Some(content) = rustudio_core::doc::content_string(Some(value.clone())).filter(|content| !content.is_empty()) else { continue; };
            if let Some(asset) = rustudio_core::assets::asset_ref(&content) {
                references.insert((asset.id, asset.version));
                continue;
            }
            if let Some(path) = content.strip_prefix("rbxasset://") {
                let path = path.replace('\\', "/");
                if !path.starts_with('/') && !path.split('/').any(|part| {
                    part == "." || part == ".." || part.ends_with(['.', ' ']) || part.contains(':')
                }) { continue; }
            }
            return Err("The avatar contains an unsupported resource address.".into());
        }
    }
    if references.len() > 128 { return Err("This avatar exceeds the resource limit.".into()); }
    let ids: Vec<_> = references.into_iter().collect();
    let bytes = deliver(session, ids.iter().filter(|(_, version)| version.is_none())
        .map(|(id, _)| json!({"assetId":id,"requestId":id.to_string()})).collect())?;
    let mut total = bytes.iter().map(Vec::len).sum::<usize>();
    let mut latest = bytes.into_iter();
    for (id, version) in ids {
        let bytes = match version {
            None => latest.next().unwrap(),
            Some(version) => {
                let bytes = versioned(session, id, version)?;
                total += bytes.len();
                if total > 96 * 1024 * 1024 { return Err("This avatar exceeds the resource memory limit.".into()); }
                bytes
            }
        };
        let path = rustudio_core::assets::cache_path(rustudio_core::assets::AssetRef { id, version });
        std::fs::create_dir_all(path.parent().unwrap()).map_err(|_| "Could not create the avatar resource cache.")?;
        std::fs::write(path, bytes).map_err(|_| "Could not cache the avatar resource.")?;
    }
    Ok(Prepared { doc, model, emotes: crate::avatar_api::emotes(session)?, r15: look.r15 })
}

pub(super) fn animation(session: &RobloxSession, id: u64) -> Result<Animation> {
    let bytes = deliver(session, vec![json!({"assetId":id,"requestId":"emote"})])?.pop().unwrap();
    let wrapper = model(&bytes)?;
    let instance = wrapper.descendants().find(|instance| instance.class == "Animation")
        .ok_or("This emote has no animation.")?;
    let frame_index = instance.children().iter().filter_map(|id| wrapper.get_by_ref(*id))
        .find(|child| child.class == "NumberValue" && child.name == "ThumbnailKeyframe")
        .and_then(|child| number(child.properties.get(&ustr("Value"))));
    let animation = ["AnimationId", "AnimationContent"].into_iter()
        .find_map(|key| rustudio_core::doc::content_string(instance.properties.get(&ustr(key)).cloned()))
        .and_then(|reference| rustudio_core::assets::asset_ref(&reference))
        .ok_or("This emote has no animation.")?;
    let bytes = match animation.version {
        None => deliver(session, vec![json!({"assetId":animation.id,"requestId":"clip"})])?.pop().unwrap(),
        Some(version) => versioned(session, animation.id, version)?,
    };
    Animation::select(model(&bytes)?, frame_index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emote_thumbnail_uses_the_authored_keyframe_index_not_a_frame_rate_or_sorted_time() {
        use rbx_dom_weak::{InstanceBuilder, WeakDom};
        let sequence = || WeakDom::new(InstanceBuilder::new("KeyframeSequence")
            .with_child(InstanceBuilder::new("Keyframe").with_property("Time", 8.0_f32))
            .with_child(InstanceBuilder::new("Keyframe").with_property("Time", 1.25_f32))
            .with_child(InstanceBuilder::new("Keyframe").with_property("Time", 4.5_f32)));
        let authored = Animation::select(sequence(), Some(3.0)).unwrap();
        assert_eq!((authored.frame_index, authored.time), (3, 4.5));
        let default = Animation::select(sequence(), None).unwrap();
        assert_eq!((default.frame_index, default.time), (2, 1.25));
        for index in [0.0, -1.0, 4.0] {
            let fallback = Animation::select(sequence(), Some(index)).unwrap();
            assert_eq!((fallback.frame_index, fallback.time), (2, 1.25));
        }
        for index in [1.5, f64::NAN, f64::INFINITY] {
            assert!(Animation::select(sequence(), Some(index)).is_err());
        }
        assert!(Animation::select(WeakDom::new(InstanceBuilder::new("KeyframeSequence")), None).is_err());
    }

    #[test]
    fn official_windows_archive_layout_is_normalized_without_permitting_path_escape() {
        use std::io::Write;
        let root = tempfile::tempdir().unwrap();
        let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        archive.add_directory("/", zip::write::SimpleFileOptions::default()).unwrap();
        archive.start_file("PlayerScripts\\CameraModule\\init.lua", zip::write::SimpleFileOptions::default()).unwrap();
        archive.write_all(b"return {}").unwrap();
        archive.start_file("CoreScripts/unused.lua", zip::write::SimpleFileOptions::default()).unwrap();
        archive.write_all(b"unused").unwrap();
        let bytes = archive.finish().unwrap().into_inner();
        unpack(&bytes, root.path(), "PlayerScripts/", "ExtraContent/scripts").unwrap();
        assert_eq!(std::fs::read(root.path().join("ExtraContent/scripts/PlayerScripts/CameraModule/init.lua")).unwrap(), b"return {}");
        assert!(!root.path().join("ExtraContent/scripts/CoreScripts").exists());
        for name in ["../escape", "/absolute", "C:/absolute", "dir/.. /escape", "dir/../escape", "dir/file:stream"] {
            let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            archive.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            archive.write_all(b"refused").unwrap();
            let bytes = archive.finish().unwrap().into_inner();
            assert!(unpack(&bytes, root.path(), "", "content/avatar").is_err(), "{name}");
        }
    }

    #[test]
    fn imported_appearance_preserves_meshes_but_cannot_carry_executable_scripts() {
        let source = rbx_dom_weak::WeakDom::new(rbx_dom_weak::InstanceBuilder::new("Model")
            .with_child(rbx_dom_weak::InstanceBuilder::new("MeshPart").with_name("Head"))
            .with_child(rbx_dom_weak::InstanceBuilder::new("Script")
                .with_child(rbx_dom_weak::InstanceBuilder::new("LocalScript")))
            .with_child(rbx_dom_weak::InstanceBuilder::new("ModuleScript")));
        let mut bytes = Vec::new();
        rbx_binary::to_writer(&mut bytes, &source, &[source.root_ref()]).unwrap();
        let decoded = model(&bytes).unwrap();
        assert!(decoded.descendants().any(|instance| instance.class == "MeshPart" && instance.name == "Head"));
        assert!(!decoded.descendants().any(|instance| rustudio_core::doc::is_a(&instance.class, "LuaSourceContainer")));
    }
}
