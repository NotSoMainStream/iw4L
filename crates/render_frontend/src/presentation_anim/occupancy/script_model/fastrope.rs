mod braid;
mod grip;
use super::{ScriptModelPoseProduct, ScriptOwnerRow};
use glam::{Mat4, Vec3, vec3};
use std::sync::Arc;

fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

#[derive(Default)]
pub(super) struct Slide {
    clock: Option<(i32, f32)>,
    hidden: Option<(super::WorldScriptModelHandle, i32)>,
}

impl Slide {
    pub(super) fn present(
        &mut self,
        product: &mut ScriptModelPoseProduct,
        camera: &frame::pose::WorldPose,
        now: i32,
    ) {
        let Some((row, sample)) = product
            .rows
            .iter()
            .enumerate()
            .find_map(|(i, r)| product.assets[r.asset_index].gpu.slide_left.map(|t| (i, t)))
        else {
            if let Some((id, end)) = self.hidden
                && (0..500).contains(&(end - now))
                && let Some(r) = product
                    .rows
                    .iter_mut()
                    .find(|r| r.entity == id && r.model.0 == "rope_test_ri")
            {
                r.camera_hidden = true;
            } else {
                self.hidden = None;
            }
            self.clock = None;
            return;
        };
        let hands = &product.rows[row];
        let model = &mut product.assets[hands.asset_index];
        let left = match self.clock {
            Some((last, before))
                if (0..150).contains(&(now - last)) && (before - sample).abs() < 0.2 =>
            {
                let predicted = before - (now - last) as f32 * 0.001;
                (predicted + (sample - 0.025 - predicted).clamp(-0.04, 0.04) * 0.045).min(before)
            }
            _ => sample,
        };
        self.clock = Some((now, left));
        let squeeze = ease(1. - (left - 3.25).abs() / 0.28) + ease(1. - (left - 1.06).abs() / 0.48);
        let mut bones = Vec::with_capacity(7);
        for sign in [1., -1.] {
            let delay = if sign > 0. { 0. } else { 0.16 };
            let reach = ease((3.94 - delay - left) / 0.54);
            let release = ease((0.96 - delay - left) / 0.51);
            let away = 1. - reach * (1. - release);
            let open = 1. - ease((3.4 - delay - left) / 0.23) * ease((left - 0.96 + delay) / 0.21);
            let slide = (left * 4.6 + sign).sin();
            let shift = vec3(
                sign * (away * 11. + release * 2.),
                -away * 1.3,
                sign * (0.47 - 0.27 * squeeze)
                    + 0.18 * slide
                    + away * if sign > 0. { 6. } else { -5. },
            );
            let hand = Mat4::from_translation(shift)
                * Mat4::from_rotation_z(sign * (0.06 * slide + 0.09 * squeeze - 0.32 * away));
            bones.push(hand);
            for side in [1., -1.] {
                bones.push(hand * grip::spread(sign, side, open));
            }
        }
        let t = (3.65 - left).clamp(0., 3.);
        let travel = if t < 0.45 {
            t * t / 0.9
        } else if t > 2.35 {
            2.45 - (3. - t).powi(2) / 1.3
        } else {
            t - 0.225
        };
        bones.push(Mat4::from_translation(
            Vec3::Z * ((travel * 18.) % braid::PERIOD),
        ));
        model.gpu.palettes[0] = bones
            .iter()
            .map(Mat4::to_cols_array_2d)
            .collect::<Arc<[_]>>();
        let eye = camera.translation();
        let up = hands.world_from_local.z_axis.truncate().normalize();
        let front = camera
            .forward()
            .reject_from_normalized(up)
            .normalize_or_zero();
        let right = front.cross(up);
        let entry = ease((3.92 - left) / 0.68);
        let exit = ease((0.85 - left) / 0.62);
        let x = -0.12 + entry * (3.72 + 0.52 * (left * 3.).sin()) + exit * 12.;
        let y = 10.95 - 1.35 * entry + exit * 3.;
        let z = -4.8 + 2.3 * entry + 0.30 * (left * 4.).cos() + 0.37 * squeeze - 6. * exit;
        let center = eye + right * x + front * y + up * z;
        let lean = (left * 2.7).sin() * 0.035 - 0.09 * (1. - entry) - 0.055 * exit;
        let pose = Mat4::from_cols(
            right.extend(0.),
            front.extend(0.),
            up.extend(0.),
            center.extend(1.),
        ) * Mat4::from_rotation_y(lean);
        for r in &mut product.rows {
            let asset = &product.assets[r.asset_index];
            if asset.dobj_state.tree.as_ref().is_some_and(|tree| {
                tree.nodes.iter().any(|node| {
                    node.state.weight > 0.
                        && matches!(
                            node.clip.as_deref(),
                            Some(
                                "bh_1_drop"
                                    | "bh_4_drop"
                                    | "bh_2_drop"
                                    | "bh_5_drop"
                                    | "bh_8_drop"
                                    | "bh_6_drop"
                            )
                        )
                })
            }) && crosses_eye(
                &asset.gpu,
                r.world_from_local.inverse().transform_point3(eye),
            ) {
                r.camera_hidden = true;
            }
        }
        let hands = &mut product.rows[row];
        hands.world_from_local = pose;
        hands.camera_hidden = false;
        let distance =
            |r: &ScriptOwnerRow| r.world_from_local.w_axis.truncate().distance_squared(eye);
        if let Some(rope) = product
            .rows
            .iter_mut()
            .filter(|r| r.model.0 == "rope_test_ri" && distance(r) < 700. * 700.)
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))
        {
            rope.camera_hidden = true;
            self.hidden = (left < 0.55).then_some((rope.entity, now + 500));
        }
    }
}

fn crosses_eye(pose: &super::gpu_skin::Pose, eye: Vec3) -> bool {
    pose.geometry.parts.iter().any(|part| {
        let Some(bones) = pose.palettes.get(part.model) else {
            return false;
        };
        part.shape.vertices().iter().step_by(16).any(|v| {
            let Some(bone) = bones.get(v.bones[0] as usize) else {
                return false;
            };
            let p = vec3(
                f32::from_bits(v.packed[0]),
                f32::from_bits(v.packed[1]),
                f32::from_bits(v.packed[2]),
            );
            Mat4::from_cols_array_2d(bone)
                .transform_point3(p)
                .distance_squared(eye)
                < 26. * 26.
        })
    })
}

pub(super) use braid::mesh;
pub(super) use grip::fit;
pub(super) use grip::skin;
