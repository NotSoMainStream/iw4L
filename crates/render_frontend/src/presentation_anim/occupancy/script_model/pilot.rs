mod soldier;
use super::{LocalPose, Mat4, Vec3};
use crate::presentation_anim::anim::xmodel_pose::PosedSmodelSurface;
use glam::{Quat, vec3};
use playerstate_iw4::buttons;
use render_gpu::contracts::skinning::PackedSkinVertex;
pub(super) use soldier::Rig;
use std::sync::Arc;

pub(super) const BONES: usize = 2;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(super) enum Seat {
    Bird(bool),
    Apache,
    Hawk(bool),
}

pub(super) fn seat(key: &str, transform: &LocalPose, eye: [f32; 3]) -> Option<Seat> {
    let key = key.rsplit('/').next()?;
    if !key.starts_with("vehicle_") {
        return None;
    }
    let p = transform
        .to_matrix()
        .inverse()
        .transform_point3(Vec3::from_array(eye));
    let seat = match key {
        "vehicle_little_bird_armed"
        | "vehicle_little_bird_bench"
        | "vehicle_little_bird_bench_afghan" => Seat::Bird(p.y > 0.),
        "vehicle_apache_mp" | "vehicle_apache" => Seat::Apache,
        "vehicle_blackhawk_minigun_hero" => Seat::Hawk(p.y > 0.),
        _ => return None,
    };
    let delta = p - seat.grip();
    (delta.x.abs() < 38. && delta.y.abs() < 12. && delta.z.abs() < 33.).then_some(seat)
}

impl Seat {
    fn grip(self) -> Vec3 {
        match self {
            Self::Bird(left) => vec3(43.4, if left { 14. } else { -14. }, -46.),
            Self::Apache => vec3(63.8, 2.35, -59.),
            Self::Hawk(left) => vec3(123., if left { 24.6 } else { -23.95 }, -95.7),
        }
    }
    fn pivot(self) -> Vec3 {
        self.grip()
            + match self {
                Self::Bird(_) => vec3(-6.4, 0., -23.8),
                Self::Apache => vec3(3., 0., -13.),
                Self::Hawk(_) => vec3(1., 0., -11.7),
            }
    }
    fn collective(self) -> Vec3 {
        self.grip()
            + match self {
                Self::Bird(_) => vec3(-7.8, 12.8, -8.9),
                Self::Apache => vec3(-6., 11.8, -4.),
                Self::Hawk(_) => vec3(-14.5, 11.2, -3.9),
            }
    }
    fn lever(self) -> Vec3 {
        match self {
            Self::Bird(_) => vec3(0.76, 0., 0.65),
            Self::Apache | Self::Hawk(_) => vec3(0.95, 0., 0.31),
        }
        .normalize()
    }
}

#[derive(Default)]
pub(super) struct Controls {
    axes: Vec3,
    time: Option<i32>,
}

impl Controls {
    pub(super) fn update(&mut self, net: &net::NetState) -> bool {
        let local = net.local_presentation();
        let active = local.snapshot().is_some_and(|snapshot| {
            let meta = &snapshot.meta;
            meta.for_client(local.client_id()).is_some_and(|client| {
                client
                    .linked_weapon_view
                    .is_some_and(|v| v.entity_num == local.client_id().0 as i32)
                    && client.lifecycle == sim::ClientLifecycle::Alive
                    && client
                        .hud_current
                        .iter()
                        .chain(&client.hud_archival)
                        .any(|h| {
                            h.color_rgba >> 24 != 0
                                && u8::try_from(h.material_index)
                                    .ok()
                                    .and_then(|i| sim::name_in_occupied(&meta.hud_materials, i))
                                    == Some(sim::flight_hmd::MATERIALS[0])
                        })
            })
        });
        if !active {
            *self = Self::default();
            return false;
        }
        let now = net.frame_clock.time();
        let dt = self
            .time
            .replace(now)
            .map_or(0, |t| now.saturating_sub(t).clamp(0, 100));
        let target = net
            .client_prediction
            .0
            .last_cmd()
            .map_or(Vec3::ZERO, |cmd| {
                let held = |mask| f32::from(u8::from(cmd.buttons & mask != 0));
                vec3(
                    cmd.forwardmove as f32 / 127.,
                    cmd.rightmove as f32 / 127.,
                    held(buttons::JUMP) - held(buttons::CROUCH | buttons::PRONE),
                )
            });
        self.axes = self.axes.lerp(target, 1. - (-0.016 * dt as f32).exp());
        true
    }

    pub(super) fn palette(&self, seat: Seat, base: &[[[f32; 4]; 4]]) -> Arc<[[[f32; 4]; 4]]> {
        let mut bones = base.to_vec();
        bones.extend(self.movement(seat).map(|matrix| matrix.to_cols_array_2d()));
        bones.into()
    }

    pub(super) fn movement(&self, seat: Seat) -> [Mat4; 2] {
        let around = |p: Vec3, q: Quat| Mat4::from_rotation_translation(q, p - q * p);
        let arm = seat.grip().z - seat.pivot().z;
        [
            around(
                seat.pivot(),
                Quat::from_rotation_x(self.axes.y * 1.65 / arm)
                    * Quat::from_rotation_y(self.axes.x * 1.65 / arm),
            ),
            around(
                seat.collective() - Vec3::X * 12.,
                Quat::from_rotation_y(-self.axes.z * 0.15),
            ),
        ]
    }
}

pub(super) fn fit(
    seat: Seat,
    surface: &mut PosedSmodelSurface,
    vertices: &mut [PackedSkinVertex],
    bone: u32,
) -> bool {
    if surface.indices.is_empty() || vertices.len() < 30_000 {
        return false;
    }
    let grip = seat.grip();
    let (back, width) = match seat {
        Seat::Bird(_) => (7., 1.35),
        Seat::Apache => (2., 2.1),
        Seat::Hawk(_) => (2.6, 1.35),
    };
    let inside = |v: &PackedSkinVertex| {
        let [x, y, z] = [0, 1, 2].map(|i| f32::from_bits(v.packed[i]));
        let d = vec3(x, y, z) - grip;
        d.y.abs() < width && d.x < 4.9 && d.x > -back && d.z < 5.6 && z > seat.pivot().z
    };
    if vertices.iter().filter(|v| inside(v)).count() < 100 {
        return false;
    }
    let handle = seat.collective();
    let mut joints: Vec<_> = vertices
        .iter()
        .map(|v| {
            if inside(v) {
                return Some(bone);
            }
            let [x, y, z] = [0, 1, 2].map(|i| f32::from_bits(v.packed[i]));
            let d = vec3(x, y, z) - handle;
            let reach = match seat {
                Seat::Bird(_) => 11.5,
                Seat::Apache => 3.,
                Seat::Hawk(_) => 17.,
            };
            (d.y.abs() < 2. && d.x >= -reach && d.x < 5. && d.z < 4.2 && d.z > -reach - 1.)
                .then_some(bone + 1)
        })
        .collect();
    loop {
        let mut changed = false;
        for tri in surface.indices.as_chunks::<3>().0 {
            let [a, b, c] = tri.map(|i| i as usize);
            if joints[a] != joints[b] || joints[b] != joints[c] {
                for i in [a, b, c] {
                    joints[i] = None;
                }
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    for (v, joint) in vertices.iter_mut().zip(joints) {
        let Some(joint) = joint else { continue };
        v.bones = [joint, 0, 0, 0];
        v.weights = [0.; 4];
    }
    true
}
