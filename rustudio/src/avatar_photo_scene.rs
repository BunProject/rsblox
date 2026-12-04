use std::collections::HashMap;

use glam::{Mat3, Vec3};
use rbx_dom_weak::{WeakDom, types::{Ref, Variant}, ustr};
use rustudio_core::{doc::{self, Document}, math::{Xform, v3}};
use rustudio_engine::rig::{self, Rig};

use crate::{account::Result, avatar_photo_assets::{Animation, Prepared}};

pub(super) struct Scene {
    pub avatar: Prepared,
    rig: Rig,
    head: Ref,
    root: Xform,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PoseStats {
    pub joint_transforms: usize,
    pub posed_parts: usize,
    pub facial_controls: usize,
}

pub(super) struct Cutout {
    pub viewport_height: f32,
    pub top: f32,
    pub diameter: f32,
}

pub(super) struct Framing {
    pub camera: Xform,
    pub focus: Vec3,
    pub field_of_view_deg: f32,
    pub cutout_field_of_view_deg: f32,
    pub distance: f32,
}

fn child_named(dom: &WeakDom, parent: Ref, name: &str) -> Option<Ref> {
    dom.get_by_ref(parent).unwrap().children().iter().copied()
        .find(|id| dom.get_by_ref(*id).unwrap().name == name)
}

impl Scene {
    pub fn new(avatar: Prepared) -> Result<Self> {
        let rig = Rig::read(&avatar.doc, avatar.model);
        let head = child_named(&avatar.doc.dom, avatar.model, "Head")
            .ok_or("This avatar has no photo head.")?;
        let Some(Variant::CFrame(root)) = avatar.doc.prop(rig.root, "CFrame") else {
            return Err("This avatar has no photo rig.".into());
        };
        let mut scene = Self { avatar, rig, head, root: Xform::from_cframe(&root) };
        scene.pose(None);
        Ok(scene)
    }

    pub fn pose(&mut self, animation: Option<&Animation>) -> PoseStats {
        let resets: Vec<_> = self.avatar.doc.dom.descendants_of(self.avatar.model).flat_map(|instance| {
            if matches!(instance.class.as_str(), "Motor6D" | "AnimationConstraint" | "Bone") {
                return vec![(instance.referent(), ustr("Transform"), Variant::CFrame(rbx_dom_weak::types::CFrame::identity()))];
            }
            if instance.class != "FaceControls" || !self.avatar.r15 { return Vec::new(); }
            instance.properties.iter().filter_map(|(name, value)| match value {
                Variant::Float32(_) => Some((instance.referent(), *name, Variant::Float32(0.0))),
                Variant::Float64(_) => Some((instance.referent(), *name, Variant::Float64(0.0))),
                _ => None,
            }).collect()
        }).collect();
        for (part, property, value) in resets { self.avatar.doc.set_prop_live(part, property, value); }
        let mut transforms = HashMap::new();
        let mut facial_controls = 0;
        if let Some(animation) = animation.filter(|_| self.avatar.r15) {
            for (parent, name, transform) in &animation.joints {
                let parent = child_named(&self.avatar.doc.dom, self.avatar.model, parent);
                let part = child_named(&self.avatar.doc.dom, self.avatar.model, name);
                let Some(joint) = self.rig.joints.iter().find(|joint| Some(joint.part0) == parent && Some(joint.part1) == part) else { continue; };
                transforms.entry(joint.motor).or_insert(*transform);
            }
            for (part, folder, control, value) in &animation.controls {
                let Some(part) = child_named(&self.avatar.doc.dom, self.avatar.model, part) else { continue; };
                let Some(controls) = child_named(&self.avatar.doc.dom, part, folder) else { continue; };
                let class = &self.avatar.doc.dom.get_by_ref(controls).unwrap().class;
                let Ok((property, value)) = rustudio_core::project_values::resolve(class, control, &serde_json::json!(value)) else { continue; };
                self.avatar.doc.set_prop_live(controls, ustr(&property), value);
                facial_controls += 1;
            }
        }
        for (motor, transform) in &transforms {
            self.avatar.doc.set_prop_live(*motor, ustr("Transform"), Variant::CFrame(transform.to_cframe()));
        }
        let pose = self.rig.solve(self.root, &transforms);
        rig::write_pose(&mut self.avatar.doc, &pose, None);
        PoseStats { joint_transforms: transforms.len(), posed_parts: pose.len(), facial_controls }
    }

    pub fn closeup(&self, cutout: &Cutout, distance_scale: f32, y_rot_deg: f32) -> Framing {
        let doc = &self.avatar.doc;
        let head = frame(doc, self.head);
        let direction = match head.rot.z_axis.y.abs() > 0.9 { true => head.rot.y_axis, false => -head.rot.z_axis };
        let back = -Vec3::new(direction.x, 0.0, direction.z).normalize();
        let target = Xform { pos: head.pos, rot: Mat3::from_cols(Vec3::Y.cross(back), Vec3::Y, back) };
        let head_size = match doc.prop(self.head, "Size").unwrap() { Variant::Vector3(size) => v3(size), _ => unreachable!() };
        let attachments: Vec<_> = doc.dom.get_by_ref(self.head).unwrap().children().iter()
            .map(|id| doc.dom.get_by_ref(*id).unwrap()).filter(|instance| doc::is_a(&instance.class, "Attachment"))
            .map(|instance| instance.name.as_str()).collect();
        let handles = doc.dom.get_by_ref(self.avatar.model).unwrap().children().iter()
            .map(|id| doc.dom.get_by_ref(*id).unwrap()).filter(|instance| doc::is_a(&instance.class, "Accoutrement"))
            .filter_map(|instance| child_named(&doc.dom, instance.referent(), "Handle"))
            .filter(|handle| {
                let attachment = doc.dom.get_by_ref(*handle).unwrap().children().iter()
                    .map(|id| doc.dom.get_by_ref(*id).unwrap()).find(|instance| doc::is_a(&instance.class, "Attachment"));
                attachment.is_none_or(|attachment| attachments.contains(&attachment.name.as_str()))
            });
        let mut minimum = Vec3::splat(f32::INFINITY);
        let mut maximum = Vec3::splat(f32::NEG_INFINITY);
        for part in std::iter::once(self.head).chain(handles) {
            let size = match doc.prop(part, "Size").unwrap() { Variant::Vector3(size) => v3(size), _ => unreachable!() };
            let part_frame = frame(doc, part);
            for x in [-0.5, 0.5] {
                for y in [-0.5, 0.5] {
                    for z in [-0.5, 0.5] {
                        let corner = part_frame.apply(size * Vec3::new(x, y, z));
                        let point = match part == self.head {
                            true => corner,
                            false => {
                                let local = head.inverse().apply(corner);
                                head.apply(Vec3::new(local.x, local.y.max(-head_size.y / 2.0), local.z))
                            }
                        };
                        let point = target.inverse().apply(point);
                        minimum = minimum.min(point);
                        maximum = maximum.max(point);
                    }
                }
            }
        }
        let focal_length = cutout.viewport_height / 2.0 / (70.0_f32.to_radians() / 2.0).tan();
        let top = cutout.viewport_height / 2.0 - cutout.top;
        let cutout_fov = top.atan2(focal_length) - (top - cutout.diameter).atan2(focal_length);
        let focus_angle = (top - cutout.diameter / 2.0).atan2(focal_length);
        let half_size = (maximum - minimum) / 2.0;
        let distance = half_size.x.max(half_size.y) * 1.1 / (cutout_fov / 2.0).tan() * distance_scale.clamp(0.5, 2.5);
        let focus = target.pos + Vec3::Y * (minimum.y + maximum.y) / 2.0;
        let pos = focus + target.rot * Mat3::from_rotation_y(y_rot_deg.clamp(-60.0, 60.0).to_radians()) * -Vec3::Z * distance;
        let back = (pos - focus).normalize();
        let right = Vec3::Y.cross(back).normalize();
        let rotation = Mat3::from_cols(right, back.cross(right), back) * Mat3::from_rotation_x(-focus_angle);
        Framing { camera: Xform { pos, rot: rotation }, focus, field_of_view_deg: 70.0, cutout_field_of_view_deg: cutout_fov.to_degrees(), distance }
    }
}

fn frame(doc: &Document, part: Ref) -> Xform {
    match doc.prop(part, "CFrame").unwrap() {
        Variant::CFrame(frame) => Xform::from_cframe(&frame),
        _ => unreachable!(),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use rbx_dom_weak::{InstanceBuilder, types::{CFrame, Vector3}};

    pub(crate) fn scene() -> Scene {
        let mut doc = Document::new_place();
        let model = doc.dom.insert(doc.workspace().unwrap(), InstanceBuilder::new("Model").with_name("Avatar"));
        let root = doc.dom.insert(model, InstanceBuilder::new("Part").with_name("HumanoidRootPart")
            .with_property("CFrame", CFrame::identity())
            .with_child(InstanceBuilder::new("Attachment").with_name("BodyBackAttachment")));
        let head = doc.dom.insert(model, InstanceBuilder::new("MeshPart").with_name("Head")
            .with_property("Size", Vector3::new(2.0, 2.0, 2.0))
            .with_child(InstanceBuilder::new("Attachment").with_name("HatAttachment")
                .with_property("CFrame", CFrame::new(Vector3::new(0.0, 1.0, 0.0), CFrame::identity().orientation)))
            .with_child(InstanceBuilder::new("FaceControls").with_name("FaceControls")));
        doc.dom.insert(head, InstanceBuilder::new("Motor6D").with_name("Neck")
            .with_property("Part0", root).with_property("Part1", head)
            .with_property("C0", CFrame::new(Vector3::new(0.0, 2.0, 0.0), CFrame::identity().orientation))
            .with_property("C1", CFrame::identity()));
        doc.dom.insert(model, InstanceBuilder::new("Accessory")
            .with_child(InstanceBuilder::new("MeshPart").with_name("Handle")
                .with_property("Size", Vector3::new(2.0, 12.0, 2.0))
                .with_child(InstanceBuilder::new("Attachment").with_name("HatAttachment")
                    .with_property("CFrame", CFrame::new(Vector3::new(0.0, 6.0, 0.0), CFrame::identity().orientation)))));
        doc.dom.insert(model, InstanceBuilder::new("Accessory")
            .with_child(InstanceBuilder::new("MeshPart").with_name("Handle")
                .with_property("Size", Vector3::new(100.0, 100.0, 100.0))
                .with_child(InstanceBuilder::new("Attachment").with_name("BodyBackAttachment"))));
        Scene::new(Prepared { doc, model, emotes: Vec::new(), r15: true }).unwrap()
    }

    #[test]
    fn native_photo_pose_solves_real_joints_and_resets_facial_channels_between_emotes() {
        let mut scene = scene();
        let neutral = frame(&scene.avatar.doc, scene.head);
        let pose = Xform { pos: Vec3::new(0.2, 0.1, 0.0), rot: Mat3::from_rotation_z(0.4) };
        let animation = Animation {
            dom: WeakDom::new(InstanceBuilder::new("KeyframeSequence")), frame_index: 1, time: 0.0,
            joints: vec![("HumanoidRootPart".into(), "Head".into(), pose),
                ("HumanoidRootPart".into(), "Head".into(), Xform { pos: Vec3::ZERO, rot: Mat3::IDENTITY })],
            controls: vec![("Head".into(), "FaceControls".into(), "JawDrop".into(), 0.8)],
        };
        let stats = scene.pose(Some(&animation));
        assert_eq!((stats.joint_transforms, stats.posed_parts, stats.facial_controls), (1, 4, 1));
        let actual = frame(&scene.avatar.doc, scene.head);
        assert!(actual.pos.abs_diff_eq(neutral.pos + pose.pos, 1e-5));
        assert!(actual.rot.abs_diff_eq(pose.rot, 1e-5));
        let controls = child_named(&scene.avatar.doc.dom, scene.head, "FaceControls").unwrap();
        assert_eq!(scene.avatar.doc.prop(controls, "JawDrop"), Some(Variant::Float32(0.8)));
        let reset = scene.pose(None);
        assert_eq!((reset.joint_transforms, reset.facial_controls), (0, 0));
        assert_eq!(frame(&scene.avatar.doc, scene.head), neutral);
        assert_eq!(scene.avatar.doc.prop(controls, "JawDrop"), Some(Variant::Float32(0.0)));
    }

    #[test]
    fn r6_photo_preserves_neutral_rig_and_authored_face_instead_of_applying_r15_emotes() {
        let mut scene = scene();
        scene.avatar.r15 = false;
        let neutral = frame(&scene.avatar.doc, scene.head);
        let controls = child_named(&scene.avatar.doc.dom, scene.head, "FaceControls").unwrap();
        scene.avatar.doc.set_prop_live(controls, ustr("JawDrop"), Variant::Float32(0.25));
        let animation = Animation {
            dom: WeakDom::new(InstanceBuilder::new("KeyframeSequence")), frame_index: 1, time: 0.0,
            joints: vec![("HumanoidRootPart".into(), "Head".into(), Xform {
                pos: Vec3::new(0.2, 0.1, 0.0), rot: Mat3::from_rotation_z(0.4),
            })],
            controls: vec![("Head".into(), "FaceControls".into(), "JawDrop".into(), 0.8)],
        };
        let stats = scene.pose(Some(&animation));
        assert_eq!((stats.joint_transforms, stats.facial_controls), (0, 0));
        assert_eq!(frame(&scene.avatar.doc, scene.head), neutral);
        assert_eq!(scene.avatar.doc.prop(controls, "JawDrop"), Some(Variant::Float32(0.25)));
        scene.pose(None);
        assert_eq!(scene.avatar.doc.prop(controls, "JawDrop"), Some(Variant::Float32(0.25)));
    }

    #[test]
    fn closeup_fits_head_attachments_clips_hanging_accessories_and_targets_the_cutout() {
        let mut scene = scene();
        let centered = Cutout { viewport_height: 600.0, top: 0.0, diameter: 600.0 };
        let base = scene.closeup(&centered, 1.0, 0.0);
        assert!((base.cutout_field_of_view_deg - 70.0).abs() < 1e-4);
        assert!((base.distance - 1.1 / 35.0_f32.to_radians().tan()).abs() < 1e-4);
        assert_eq!(base.focus, Vec3::new(0.0, 2.0, 0.0));
        assert!((scene.closeup(&centered, -10.0, 0.0).distance / base.distance - 0.5).abs() < 1e-5);
        assert!((scene.closeup(&centered, 10.0, 0.0).distance / base.distance - 2.5).abs() < 1e-5);
        assert!(scene.closeup(&centered, 1.0, 90.0).camera.pos.abs_diff_eq(scene.closeup(&centered, 1.0, 60.0).camera.pos, 1e-5));
        assert!(scene.closeup(&centered, 1.0, -90.0).camera.pos.abs_diff_eq(scene.closeup(&centered, 1.0, -60.0).camera.pos, 1e-5));
        let cutout = Cutout { viewport_height: 600.0, top: 60.0, diameter: 300.0 };
        let framing = scene.closeup(&cutout, 1.0, 35.0);
        let focus = framing.camera.inverse().apply(framing.focus);
        let projected_y = focus.y / -focus.z / (framing.field_of_view_deg.to_radians() / 2.0).tan();
        assert!((projected_y - 0.3).abs() < 1e-5);
        let vertical = Xform { pos: Vec3::ZERO, rot: Mat3::from_rotation_x(std::f32::consts::FRAC_PI_2) };
        scene.avatar.doc.set_prop_live(scene.head, ustr("CFrame"), Variant::CFrame(vertical.to_cframe()));
        let framing = scene.closeup(&cutout, 1.0, 0.0);
        assert!(framing.camera.pos.is_finite() && framing.camera.rot.is_finite());
    }
}
