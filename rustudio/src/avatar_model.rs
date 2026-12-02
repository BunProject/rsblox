use std::collections::HashMap;
use std::io::Cursor;
use glam::Vec3;
use serde::Deserialize;
use crate::account::{Result, RobloxSession};
use crate::assets;

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
}

pub(crate) struct Material {
    pub color: [f32; 4],
    pub image: Option<egui::ColorImage>,
}
pub(crate) struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub material: usize,
}
pub(crate) struct Scene {
    pub meshes: Vec<Mesh>,
    pub materials: Vec<Material>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Thumbnail { state: State, image_url: Option<String> }
#[derive(Debug, Deserialize, PartialEq)]
enum State { Completed, Pending, InReview, Blocked, Error, TemporarilyUnavailable, #[serde(other)] Unknown }
#[derive(Deserialize)]
struct Export { obj: String, mtl: String, textures: Vec<String> }

fn address(base: &str, resource: &str) -> Result<url::Url> {
    // Bare exports are CDN identifiers, each with its own shard; URLs and explicit paths keep their origin.
    let resolved = match resource.contains(['/', '.', ':', '?', '#']) {
        true => url::Url::parse(base).and_then(|base| base.join(resource)),
        false => {
            let shard = resource.bytes().fold(31, |shard, byte| shard ^ byte) % 8;
            url::Url::parse(&format!("https://t{shard}.rbxcdn.com/{resource}"))
        }
    };
    resolved.map_err(|_| "Roblox returned an invalid 3D asset reference.".into())
}

pub(crate) struct Preview {
    pub scene: Scene,
    pub image: Option<egui::ColorImage>,
}

fn thumbnail(session: &RobloxSession, user: u64, avatar: Option<&crate::avatar_api::Avatar>, kind: &str) -> Result<String> {
    for attempt in 0..6 {
        let thumbnail: Thumbnail = match avatar {
            Some(avatar) => crate::diagnostics::decode(
                session.post("https://avatar.roblox.com/v1/avatar/render", &avatar.render_body(kind))?,
                "https://avatar.roblox.com/v1/avatar/render",
            )?,
            None => session.get(&format!("https://thumbnails.roblox.com/v1/users/avatar-3d?userId={user}"))?,
        };
        crate::diagnostics::event("avatar3d", &format!("thumbnail type={kind} draft={} attempt={} state={:?}", avatar.is_some(), attempt + 1, thumbnail.state));
        if thumbnail.state == State::Completed {
            return thumbnail.image_url.ok_or_else(|| "Roblox returned a completed avatar without an asset URL.".into());
        }
        if thumbnail.state != State::Pending && thumbnail.state != State::InReview {
            return Err("Roblox could not generate this avatar. Use Refresh to try again.".into());
        }
        if attempt < 5 { std::thread::sleep(std::time::Duration::from_secs(2)); }
    }
    Err("Avatar is still being generated. Use Refresh to try again.".into())
}

pub(crate) fn load(session: &RobloxSession, user: u64, avatar: Option<&crate::avatar_api::Avatar>) -> Result<Preview> {
    let address_3d = thumbnail(session, user, avatar, "3d")?;
    let descriptor: Export = crate::diagnostics::json(&assets::bytes(&address_3d, 2 * 1024 * 1024)?, &address_3d)?;
    if descriptor.textures.len() > 64 { return Err("This avatar has too many texture files.".into()); }
    let obj = assets::bytes(address(&address_3d, &descriptor.obj)?.as_str(), 32 * 1024 * 1024)?;
    let mtl = assets::bytes(address(&address_3d, &descriptor.mtl)?.as_str(), 2 * 1024 * 1024)?;
    let mut textures = HashMap::new();
    let mut pixels = 0;
    for resource in descriptor.textures {
        let resolved = address(&address_3d, &resource)?;
        let image = assets::image(resolved.as_str())?;
        pixels += image.pixels.len();
        if pixels > 16_777_216 { return Err("This avatar's textures exceed the memory limit.".into()); }
        let name = texture_name(resolved.as_str()).to_owned();
        textures.insert(name, image);
    }
    let scene = parse(&obj, &mtl, textures)?;
    crate::diagnostics::event("avatar3d", &format!("loaded meshes={} materials={} texture_pixels={pixels}", scene.meshes.len(), scene.materials.len()));
    let image = avatar.map(|avatar| thumbnail(session, user, Some(avatar), "2d").and_then(|url| assets::image(&url))).transpose()?;
    Ok(Preview { scene, image })
}

fn texture_name(reference: &str) -> &str {
    reference.split(['?', '#']).next().unwrap().rsplit('/').next().unwrap()
}
pub(crate) fn parse(obj: &[u8], mtl: &[u8], images: HashMap<String, egui::ColorImage>) -> Result<Scene> {
    let options = tobj::LoadOptions { triangulate: true, single_index: true, ..Default::default() };
    let obj = std::str::from_utf8(obj).map_err(|_| "Could not parse the avatar's OBJ mesh.")?;
    let mut prepared = String::with_capacity(obj.len() + 32);
    if !obj.lines().any(|line| line.split_whitespace().next() == Some("mtllib")) {
        prepared.push_str("mtllib avatar.mtl\n");
    }
    for line in obj.lines() {
        let mut words = line.split_whitespace();
        // Roblox exports RGBA on vertices; this renderer takes colors from the descriptor's MTL.
        if words.next() == Some("v") && words.clone().count() == 7 {
            prepared.push('v');
            for coordinate in words.take(3) {
                prepared.push(' ');
                prepared.push_str(coordinate);
            }
            prepared.push('\n');
            continue;
        }
        prepared.push_str(line);
        prepared.push('\n');
    }
    let (models, materials) = tobj::load_obj_buf(&mut Cursor::new(prepared.as_bytes()), &options, |_| tobj::load_mtl_buf(&mut Cursor::new(mtl)))
        .map_err(|_| "Could not parse the avatar's OBJ mesh.")?;
    let materials = materials.map_err(|_| "Could not parse the avatar's materials.")?;
    let mut scene = Scene { meshes: Vec::new(), materials: Vec::new() };
    for material in materials {
        let diffuse = material.diffuse.unwrap_or([1.0; 3]);
        let alpha = material.dissolve.unwrap_or(1.0);
        if !diffuse.iter().chain([&alpha]).all(|v| v.is_finite() && (0.0..=1.0).contains(v)) {
            return Err("The avatar has invalid material colors.".into());
        }
        let image = match material.diffuse_texture {
            Some(texture) => {
                let name = texture_name(&texture);
                Some(images.get(name).cloned().ok_or("An avatar material's texture is missing.")?)
            }
            None => None,
        };
        scene.materials.push(Material { color: [diffuse[0], diffuse[1], diffuse[2], alpha], image });
    }
    let fallback = scene.materials.len();
    scene.materials.push(Material { color: [0.7, 0.7, 0.72, 1.0], image: None });
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    let mut total = 0;
    for model in models {
        let mesh = model.mesh;
        let count = mesh.positions.len() / 3;
        total += count;
        if count == 0 || mesh.indices.is_empty() { continue }
        if mesh.positions.len() % 3 != 0 || total > 500_000 || mesh.indices.len() > 3_000_000
            || mesh.indices.len() % 3 != 0 || mesh.indices.iter().any(|&i| i as usize >= count)
            || !mesh.positions.iter().chain(&mesh.normals).chain(&mesh.texcoords).all(|v| v.is_finite())
            || (!mesh.normals.is_empty() && mesh.normals.len() != count * 3)
            || (!mesh.texcoords.is_empty() && mesh.texcoords.len() != count * 2)
            || mesh.material_id.is_some_and(|i| i >= fallback) {
            return Err("The avatar contains invalid or oversized mesh data.".into());
        }
        let mut vertices = Vec::with_capacity(count);
        for i in 0..count {
            let p = Vec3::from_slice(&mesh.positions[i * 3..i * 3 + 3]);
            min = min.min(p); max = max.max(p);
            let normal = match mesh.normals.is_empty() { true => [0.0; 3], false => Vec3::from_slice(&mesh.normals[i * 3..i * 3 + 3]).normalize_or_zero().to_array() };
            let uv = match mesh.texcoords.is_empty() { true => [0.0; 2], false => [mesh.texcoords[i * 2], 1.0 - mesh.texcoords[i * 2 + 1]] };
            vertices.push(Vertex { position: p.to_array(), normal, uv });
        }
        if mesh.normals.is_empty() {
            for tri in mesh.indices.as_chunks::<3>().0 {
                let [a, b, c] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
                let normal = (Vec3::from_array(vertices[b].position) - Vec3::from_array(vertices[a].position))
                    .cross(Vec3::from_array(vertices[c].position) - Vec3::from_array(vertices[a].position));
                for i in [a, b, c] { vertices[i].normal = (Vec3::from_array(vertices[i].normal) + normal).to_array(); }
            }
            for vertex in &mut vertices { vertex.normal = Vec3::from_array(vertex.normal).normalize_or_zero().to_array(); }
        }
        scene.meshes.push(Mesh { vertices, indices: mesh.indices, material: mesh.material_id.unwrap_or(fallback) });
    }
    let extent = (max - min).max_element();
    if scene.meshes.is_empty() || !extent.is_finite() || extent <= 0.00001 {
        return Err("The avatar export has no usable geometry.".into());
    }
    let center = (min + max) * 0.5;
    for mesh in &mut scene.meshes {
        for vertex in &mut mesh.vertices { vertex.position = ((Vec3::from_array(vertex.position) - center) * (2.0 / extent)).to_array(); }
    }
    scene.ground((min.y - center.y) * (2.0 / extent));
    Ok(scene)
}

impl Scene {
    fn ground(&mut self, y: f32) {
        let material = self.materials.len();
        self.materials.push(Material { color: [0.16, 0.17, 0.19, 1.0], image: None });
        let mut vertices = vec![Vertex { position: [0.0, y - 0.02, 0.0], normal: [0.0, 1.0, 0.0], uv: [0.5; 2] }];
        for i in 0..=48 {
            let angle = i as f32 * std::f32::consts::TAU / 48.0;
            vertices.push(Vertex { position: [angle.cos() * 0.8, y - 0.02, angle.sin() * 0.8], normal: [0.0, 1.0, 0.0], uv: [0.0; 2] });
        }
        self.meshes.push(Mesh { vertices, indices: (1..=48).flat_map(|i| [0, i + 1, i]).collect(), material });
    }

    pub fn mannequin() -> Self {
        let mut scene = Self { meshes: Vec::new(), materials: vec![Material { color: [0.55, 0.57, 0.61, 1.0], image: None }] };
        for (center, size) in [([0.0, 0.68, 0.0], [0.47, 0.47, 0.47]), ([0.0, 0.12, 0.0], [0.7, 0.64, 0.38]),
            ([-0.49, 0.12, 0.0], [0.26, 0.64, 0.34]), ([0.49, 0.12, 0.0], [0.26, 0.64, 0.34]),
            ([-0.18, -0.56, 0.0], [0.32, 0.69, 0.36]), ([0.18, -0.56, 0.0], [0.32, 0.69, 0.36])] {
            let center = Vec3::from_array(center);
            let half = Vec3::from_array(size) * 0.5;
            let mut mesh = Mesh { vertices: Vec::new(), indices: Vec::new(), material: 0 };
            for (normal, u, v) in [(Vec3::X, Vec3::Z, Vec3::Y), (-Vec3::X, -Vec3::Z, Vec3::Y),
                (Vec3::Y, Vec3::X, Vec3::Z), (-Vec3::Y, Vec3::X, -Vec3::Z),
                (Vec3::Z, -Vec3::X, Vec3::Y), (-Vec3::Z, Vec3::X, Vec3::Y)] {
                let base = mesh.vertices.len() as u32;
                for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                    let p = center + (normal + u * x + v * y) * half;
                    mesh.vertices.push(Vertex { position: p.to_array(), normal: normal.to_array(), uv: [(x + 1.0) * 0.5, (y + 1.0) * 0.5] });
                }
                mesh.indices.extend([base, base + 2, base + 1, base, base + 3, base + 2]);
            }
            scene.meshes.push(mesh);
        }
        scene.ground(-0.91);
        scene
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn export_resources_accept_opaque_cdn_paths_and_keep_downloads_on_roblox() {
        let base = "https://t6.rbxcdn.com/30DAY-export";
        for reference in ["30DAY-abcdef0123456789-model", "hash.obj", "models/mesh.obj", "https://t2.rbxcdn.com/mesh"] {
            let resolved = address(base, reference).unwrap();
            assert!(resolved.host_str().unwrap().ends_with(".rbxcdn.com"));
        }
        assert_eq!(address(base, "30DAY-abcdef-model").unwrap().as_str(), "https://t0.rbxcdn.com/30DAY-abcdef-model");
        assert_eq!(address(base, "abcdef0123456789").unwrap().as_str(), "https://t1.rbxcdn.com/abcdef0123456789");
        assert_eq!(address(base, "30DAY-0123456789abcdef0123456789abcdef").unwrap().as_str(), "https://t5.rbxcdn.com/30DAY-0123456789abcdef0123456789abcdef");
        assert_eq!(address(base, "models/mesh.obj").unwrap().as_str(), "https://t6.rbxcdn.com/models/mesh.obj");
        assert_eq!(address(base, "https://t2.rbxcdn.com/mesh").unwrap().as_str(), "https://t2.rbxcdn.com/mesh");
        for reference in ["https://attacker.test/model", "//attacker.test/texture", "http://t0.rbxcdn.com/mesh", "https://t0.rbxcdn.com:444/mesh", "https://user:secret@t0.rbxcdn.com/mesh"] {
            assert!(assets::bytes(address(base, reference).unwrap().as_str(), 1024).is_err());
        }
        assert_eq!(texture_name("https://t2.rbxcdn.com/30DAY-texture?token=not-a-filename"), "30DAY-texture");
        let obj = b"mtllib avatar.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nusemtl body\nf 1 2 3\n";
        let images = HashMap::from([("30DAY-texture".into(), egui::ColorImage::filled([2, 2], egui::Color32::WHITE))]);
        let scene = parse(obj, b"newmtl body\nmap_Kd https://t2.rbxcdn.com/30DAY-texture?token=not-a-filename\n", images).unwrap();
        assert!(scene.materials[0].image.is_some());
    }
    #[test]
    fn rgba_vertices_and_descriptor_materials_keep_the_saved_avatar_textures() {
        let obj = b"g Body\nv 0 0 0 1 1 1 1\nv 1 0 0 1 1 1 1\nv 0 1 0 1 1 1 1\nvt 0 0\nvt 1 0\nvt 0 1\nusemtl body\nf 1/1 2/2 3/3\n";
        let images = HashMap::from([("30DAY-texture".into(), egui::ColorImage::filled([2, 2], egui::Color32::WHITE))]);
        let scene = parse(obj, b"newmtl body\nKd 1 1 1\nmap_Kd 30DAY-texture\n", images).unwrap();
        assert_eq!(scene.meshes[0].indices.len(), 3);
        assert_eq!(scene.meshes[0].material, 0);
        assert!(scene.materials[0].image.is_some());
        assert!(scene.meshes[0].vertices.iter().all(|vertex| vertex.position.iter().all(|value| value.is_finite())));
    }
    #[test]
    fn textured_obj_is_triangulated_normalized_and_rejects_bad_geometry() {
        let obj = b"mtllib avatar.mtl\nv -1 0 0\nv 1 0 0\nv 1 2 0\nv -1 2 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nusemtl body\nf 1/1 2/2 3/3 4/4\n";
        let mut images = HashMap::new();
        images.insert("texture".into(), egui::ColorImage::filled([2, 2], egui::Color32::WHITE));
        let scene = parse(obj, b"newmtl body\nKd 1 1 1\nmap_Kd texture\n", images).unwrap();
        assert_eq!(scene.meshes[0].indices.len(), 6);
        assert_eq!(scene.meshes[0].vertices[0].uv, [0.0, 1.0]);
        assert!(scene.meshes[0].vertices.iter().all(|v| v.position.iter().all(|x| x.abs() <= 1.0)));
        assert!(scene.materials[0].image.is_some());
        assert!(parse(b"v NaN 0 0\nf 1 1 1", b"", HashMap::new()).is_err());
    }
}
