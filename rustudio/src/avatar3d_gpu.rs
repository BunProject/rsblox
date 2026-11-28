use eframe::egui_wgpu::{RenderState, wgpu};
use wgpu::util::DeviceExt;
use glam::{Mat4, Vec3};
use crate::avatar_model::{Scene, Vertex};

pub(crate) struct Camera { pub yaw: f32, pub pitch: f32, pub distance: f32 }
impl Default for Camera {
    fn default() -> Self { Self { yaw: std::f32::consts::PI + 0.25, pitch: 0.12, distance: 3.9 } }
}
impl Camera {
    pub fn drag(&mut self, delta: egui::Vec2) {
        self.yaw -= delta.x * 0.01;
        self.pitch = (self.pitch + delta.y * 0.008).clamp(-0.6, 0.85);
    }
    pub fn zoom(&mut self, factor: f32) { self.distance = (self.distance / factor).clamp(1.6, 12.0); }
    fn matrix(&self, aspect: f32) -> Mat4 {
        let eye = Vec3::new(self.yaw.sin() * self.pitch.cos(), self.pitch.sin(), self.yaw.cos() * self.pitch.cos()) * self.distance;
        Mat4::perspective_rh(40_f32.to_radians(), aspect, 0.01, 100.0) * Mat4::look_at_rh(eye, Vec3::ZERO, Vec3::Y)
    }
}

struct DrawMesh { vertices: wgpu::Buffer, indices: wgpu::Buffer, count: u32, material: usize }
struct Target { color: wgpu::TextureView, depth: wgpu::TextureView, msaa: Option<wgpu::TextureView>, size: [u32; 2] }
pub(crate) struct Gpu {
    state: RenderState,
    pipeline: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    camera_bind: wgpu::BindGroup,
    material_layout: wgpu::BindGroupLayout,
    meshes: Vec<DrawMesh>,
    materials: Vec<wgpu::BindGroup>,
    target: Option<Target>,
    texture_id: Option<egui::TextureId>,
    pub revision: u64,
    samples: u32,
}

impl Gpu {
    pub fn new(state: RenderState) -> Self {
        let device = &state.device;
        let camera_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("avatar camera"), entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0, visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None,
            }],
        });
        let material_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("avatar material"), entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("avatar 3D shader"), source: wgpu::ShaderSource::Wgsl(include_str!("avatar3d.wgsl").into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("avatar 3D pipeline"), bind_group_layouts: &[Some(&camera_layout), Some(&material_layout)], immediate_size: 0,
        });
        let samples = match [wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureFormat::Depth32Float].iter()
            .all(|&format| state.adapter.get_texture_format_features(format).flags.contains(wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4)) {
            true => 4, false => 1,
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("avatar 3D"), layout: Some(&layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vertex"), compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<Vertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2] })] },
            fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some("fragment"), compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: wgpu::TextureFormat::Rgba8Unorm, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })] }),
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState { format: wgpu::TextureFormat::Depth32Float, depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual), stencil: Default::default(), bias: Default::default() }),
            multisample: wgpu::MultisampleState { count: samples, ..Default::default() }, multiview_mask: None, cache: None,
        });
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("avatar camera"), contents: bytemuck::cast_slice(&Mat4::IDENTITY.to_cols_array()), usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let camera_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("avatar camera"), layout: &camera_layout, entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
        });
        Self { state, pipeline, uniform, camera_bind, material_layout, meshes: Vec::new(), materials: Vec::new(), target: None, texture_id: None, revision: u64::MAX, samples }
    }

    pub fn upload(&mut self, scene: Option<&Scene>, revision: u64) {
        self.meshes.clear(); self.materials.clear(); self.revision = revision;
        let Some(scene) = scene else { return };
        let device = &self.state.device;
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor { label: Some("avatar diffuse"), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        for material in &scene.materials {
            let (size, rgba) = match &material.image {
                Some(image) => ([image.size[0] as u32, image.size[1] as u32], image.pixels.iter().flat_map(|p| p.to_srgba_unmultiplied()).collect::<Vec<_>>()),
                None => ([1, 1], vec![255; 4]),
            };
            let texture = device.create_texture_with_data(&self.state.queue, &wgpu::TextureDescriptor {
                label: Some("avatar diffuse"), size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1,
                dimension: wgpu::TextureDimension::D2, format: wgpu::TextureFormat::Rgba8UnormSrgb, usage: wgpu::TextureUsages::TEXTURE_BINDING, view_formats: &[],
            }, wgpu::util::TextureDataOrder::LayerMajor, &rgba);
            let view = texture.create_view(&Default::default());
            let color = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("avatar color"), contents: bytemuck::cast_slice(&material.color), usage: wgpu::BufferUsages::UNIFORM });
            self.materials.push(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("avatar material"), layout: &self.material_layout, entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
                    wgpu::BindGroupEntry { binding: 2, resource: color.as_entire_binding() },
                ],
            }));
        }
        for mesh in &scene.meshes {
            self.meshes.push(DrawMesh {
                vertices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("avatar vertices"), contents: bytemuck::cast_slice(&mesh.vertices), usage: wgpu::BufferUsages::VERTEX }),
                indices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("avatar indices"), contents: bytemuck::cast_slice(&mesh.indices), usage: wgpu::BufferUsages::INDEX }),
                count: mesh.indices.len() as u32, material: mesh.material,
            });
        }
    }

    fn resize(&mut self, size: [u32; 2]) {
        if self.target.as_ref().is_some_and(|target| target.size == size) { return }
        let device = &self.state.device;
        let make = |format, sample_count, usage| device.create_texture(&wgpu::TextureDescriptor {
            label: Some("avatar viewport"), size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 }, mip_level_count: 1,
            sample_count, dimension: wgpu::TextureDimension::D2, format, usage, view_formats: &[],
        }).create_view(&Default::default());
        let color = make(wgpu::TextureFormat::Rgba8Unorm, 1, wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC);
        let depth = make(wgpu::TextureFormat::Depth32Float, self.samples, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let msaa = (self.samples > 1).then(|| make(wgpu::TextureFormat::Rgba8Unorm, self.samples, wgpu::TextureUsages::RENDER_ATTACHMENT));
        let mut renderer = self.state.renderer.write();
        match self.texture_id {
            Some(id) => renderer.update_egui_texture_from_wgpu_texture(device, &color, wgpu::FilterMode::Linear, id),
            None => self.texture_id = Some(renderer.register_native_texture(device, &color, wgpu::FilterMode::Linear)),
        }
        self.target = Some(Target { color, depth, msaa, size });
    }

    pub fn render(&mut self, size: [u32; 2], camera: &Camera) -> egui::TextureId {
        self.resize(size);
        let target = self.target.as_ref().unwrap();
        self.state.queue.write_buffer(&self.uniform, 0, bytemuck::cast_slice(&camera.matrix(size[0] as f32 / size[1] as f32).to_cols_array()));
        let mut encoder = self.state.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("avatar frame") });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("avatar 3D pass"), color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target.msaa.as_ref().unwrap_or(&target.color), resolve_target: target.msaa.as_ref().map(|_| &target.color), depth_slice: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.106, g: 0.11, b: 0.125, a: 1.0 }), store: wgpu::StoreOp::Store },
                })], depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &target.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }), stencil_ops: None }),
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.camera_bind, &[]);
            for mesh in &self.meshes {
                pass.set_bind_group(1, &self.materials[mesh.material], &[]);
                pass.set_vertex_buffer(0, mesh.vertices.slice(..));
                pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..mesh.count, 0, 0..1);
            }
        }
        self.state.queue.submit([encoder.finish()]);
        self.texture_id.unwrap()
    }
}
impl Drop for Gpu {
    fn drop(&mut self) { if let Some(id) = self.texture_id { self.state.renderer.write().free_texture(&id); } }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires a native Vulkan adapter; renders actual textured triangles and reads back GPU output"]
    fn native_gpu_renders_textures_depth_and_orbit_and_clears_old_meshes() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor { backends: wgpu::Backends::VULKAN, ..wgpu::InstanceDescriptor::new_without_display_handle() });
        let state = pollster::block_on(RenderState::create(&Default::default(), &instance, None, Default::default())).unwrap();
        let mut gpu = Gpu::new(state);
        let obj = b"mtllib avatar.mtl\nv -1 -1 -0.3\nv 1 -1 -0.3\nv 1 1 -0.3\nv -1 1 -0.3\nv -1 -1 0.3\nv 1 -1 0.3\nv 1 1 0.3\nv -1 1 0.3\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\no near\nusemtl near\nf 1/1 4/4 3/3 2/2\no far\nusemtl far\nf 5/1 8/4 7/3 6/2\n";
        let mut textures = std::collections::HashMap::new();
        textures.insert("blue".into(), egui::ColorImage::filled([2, 2], egui::Color32::from_rgb(10, 120, 255)));
        let scene = crate::avatar_model::parse(obj, b"newmtl near\nKd 1 1 1\nmap_Kd blue\nnewmtl far\nKd 1 0 0\n", textures).unwrap();
        gpu.upload(Some(&scene), 1);
        let mut camera = Camera { yaw: std::f32::consts::PI, pitch: 0.0, distance: 3.9 };
        fn read(gpu: &mut Gpu, camera: &Camera) -> Vec<u8> {
            gpu.render([256, 256], camera);
            let buffer = gpu.state.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("3D readback"), size: 256 * 256 * 4, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false,
            });
            let mut encoder = gpu.state.device.create_command_encoder(&Default::default());
            encoder.copy_texture_to_buffer(gpu.target.as_ref().unwrap().color.texture().as_image_copy(),
                wgpu::TexelCopyBufferInfo { buffer: &buffer, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(1024), rows_per_image: None } },
                wgpu::Extent3d { width: 256, height: 256, depth_or_array_layers: 1 });
            gpu.state.queue.submit([encoder.finish()]);
            let (tx, rx) = std::sync::mpsc::channel();
            buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| tx.send(result).unwrap());
            gpu.state.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: Some(std::time::Duration::from_secs(10)) }).unwrap();
            rx.recv().unwrap().unwrap();
            let pixels = buffer.slice(..).get_mapped_range().unwrap().to_vec();
            buffer.unmap();
            pixels
        }
        let before = read(&mut gpu, &camera);
        let center = (128 * 256 + 128) * 4;
        assert!(before[center + 2] > before[center + 1] && before[center + 1] > before[center], "near textured blue face must occlude the later red face");
        camera.drag(egui::vec2(80.0, 20.0));
        assert_ne!(before, read(&mut gpu, &camera));
        gpu.upload(None, 2);
        let cleared = read(&mut gpu, &camera);
        assert_eq!(&cleared[center..center + 3], &[27, 28, 32]);
    }

    #[test]
    fn orbit_and_zoom_are_real_camera_transforms_and_remain_bounded() {
        let mut camera = Camera::default();
        let before = camera.matrix(1.0);
        camera.drag(egui::vec2(100.0, 10000.0));
        assert_ne!(before, camera.matrix(1.0));
        assert_eq!(camera.pitch, 0.85);
        camera.zoom(1000.0); assert_eq!(camera.distance, 1.6);
        camera.zoom(0.001); assert_eq!(camera.distance, 12.0);
        assert!(camera.matrix(0.6).is_finite());
    }
}
