use super::{LocalPose, Mat4, Vec3};
use crate::presentation_anim::anim::xmodel_pose::PosedSmodelSurface;
use glam::{Quat, vec3};
use playerstate_iw4::buttons;
use render_gpu::contracts::skinning::PackedSkinVertex;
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
    fn colors(self) -> [[f32; 2]; 4] {
        match self {
            Self::Bird(_) => [
                [0.6084, 0.7861],
                [0.1299, 0.0889],
                [0.458, 0.4033],
                [0.5674, 0.7041],
            ],
            Self::Apache => [
                [0.2803, 0.7041],
                [0.2803, 0.8408],
                [0.3896, 0.1572],
                [0.0889, 0.6494],
            ],
            Self::Hawk(_) => [
                [0.9502, 0.6768],
                [0.8955, 0.7998],
                [0.7451, 0.6631],
                [0.1709, 0.7451],
            ],
        }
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
        let around =
            |p: Vec3, q: Quat| Mat4::from_rotation_translation(q, p - q * p).to_cols_array_2d();
        let arm = seat.grip().z - seat.pivot().z;
        let mut bones = base.to_vec();
        bones.push(around(
            seat.pivot(),
            Quat::from_rotation_x(self.axes.y * 1.65 / arm)
                * Quat::from_rotation_y(self.axes.x * 1.65 / arm),
        ));
        bones.push(around(
            seat.collective() - Vec3::X * 12.,
            Quat::from_rotation_y(-self.axes.z * 0.15),
        ));
        bones.into()
    }
}

pub(super) fn fit(
    seat: Seat,
    surface: &mut PosedSmodelSurface,
    vertices: &mut Vec<PackedSkinVertex>,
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
    let mut mesh = Mesh {
        surface,
        vertices,
        colors: seat.colors(),
        bone,
    };
    mesh.body(seat);
    mesh.surface.vert_n = mesh.vertices.len();
    true
}

struct Mesh<'a> {
    surface: &'a mut PosedSmodelSurface,
    vertices: &'a mut Vec<PackedSkinVertex>,
    colors: [[f32; 2]; 4],
    bone: u32,
}
impl Mesh<'_> {
    fn tube(&mut self, a: Vec3, b: Vec3, r: [f32; 2], color: usize, joint: u32, blend: bool) {
        let axis = (b - a).normalize();
        let side = if axis.z.abs() > 0.95 {
            Vec3::X
        } else {
            axis.cross(Vec3::Z).normalize()
        };
        let up = axis.cross(side);
        let [u, v] = self.colors[color];
        let uv = fx_iw4::trail_pack_texcoord(u, v);
        let start = self.vertices.len() as u32;
        const N: u32 = 12;
        let smooth = &[
            (0., 0., -1.),
            (0.04, 0.78, -0.6),
            (0.14, 1., -0.12),
            (0.76, 1., 0.1),
            (0.95, 0.86, 0.5),
            (1., 0., 1.),
        ];
        let sleeve = &[
            (0., 0.01, -1.),
            (0.06, 0.91, -0.5),
            (0.23, 1.12, 0.),
            (0.31, 1., 0.45),
            (0.35, 1.09, -0.5),
            (0.41, 1.13, 0.12),
            (0.49, 0.94, 0.51),
            (0.54, 1.07, -0.4),
            (0.66, 1.04, 0.1),
            (0.71, 0.91, 0.45),
            (0.75, 0.99, -0.4),
            (0.81, 0.95, 0.28),
            (0.87, 0.77, 0.5),
            (1., 0.01, 1.),
        ];
        let profile: &[(f32, f32, f32)] = if blend { sleeve } else { smooth };
        for (row, &(t, radius, slope)) in profile.iter().enumerate() {
            let center = a.lerp(b, t);
            for i in 0..N {
                let (sin, cos) = (std::f32::consts::TAU * i as f32 / N as f32).sin_cos();
                let wrinkle = if blend {
                    0.16 * (sin * (t * 19.).sin() + cos * (t * 17.).cos())
                } else {
                    0.
                };
                let pos = center + axis * wrinkle + radius * (side * cos * r[0] + up * sin * r[1]);
                let normal =
                    ((side * cos + up * sin) * (1. - slope * slope) + axis * slope).normalize();
                let tangent = up * cos - side * sin;
                let [x, y, z] = pos.to_array().map(f32::to_bits);
                let packed = [
                    x,
                    y,
                    z,
                    (-1f32).to_bits(),
                    u32::MAX,
                    uv,
                    fx_iw4::trail_pack_normal(normal.to_array()),
                    fx_iw4::trail_pack_normal(tangent.to_array()),
                ];
                let mut bytes = [0; 32];
                for (chunk, value) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(packed) {
                    chunk.copy_from_slice(&value.to_le_bytes());
                }
                self.surface.packed_vertices.push(bytes);
                self.vertices.push(PackedSkinVertex {
                    packed,
                    bones: [joint, 0, 0, 0],
                    weights: [0., if blend { 1. - t } else { 0. }, 0., 0.],
                });
                if row > 0 {
                    let base = start + (row as u32 - 1) * N;
                    let l = base + i;
                    let h = base + (i + 1) % N;
                    self.surface.indices.extend([l, l + N, h, h, l + N, h + N]);
                }
            }
        }
    }

    fn body(&mut self, seat: Seat) {
        let grip = seat.grip();
        let height = match seat {
            Seat::Bird(_) => -10.,
            Seat::Apache => -3.1,
            Seat::Hawk(_) => -1.2,
        };
        for sign in [-1., 1.] {
            let knee = grip + vec3(0., sign * 5.8, height);
            let hip = knee
                + vec3(
                    -26.,
                    -sign * 2.6,
                    if matches!(seat, Seat::Hawk(_)) {
                        0.
                    } else {
                        -2.
                    },
                );
            self.tube(hip, knee + Vec3::X * 2., [3.5, 3.6], 0, 0, false);
            self.tube(
                knee + Vec3::Z * 2.,
                knee + vec3(7., sign, -16.),
                [2.85, 2.9],
                0,
                0,
                false,
            );
            self.tube(
                knee - Vec3::X * 5. - Vec3::Z * 0.75,
                knee - Vec3::X * 3.6 - Vec3::Z * 0.6,
                [3.62, 3.75],
                1,
                0,
                false,
            );
            self.tube(
                knee + vec3(-2.6, 0., 2.),
                knee + vec3(3.2, 0., -1.),
                [2.8, 1.9],
                1,
                0,
                false,
            );
            self.tube(
                knee + vec3(-2.1, 0., 3.),
                knee + vec3(3.6, 0., 0.),
                [2.35, 1.25],
                0,
                0,
                false,
            );
            let ankle = knee + vec3(6., sign, -13.);
            self.tube(
                ankle + Vec3::Z * 3.,
                ankle - Vec3::Z * 3.,
                [2.65, 2.7],
                1,
                0,
                false,
            );
            self.tube(
                ankle - vec3(1.8, 0., 2.),
                ankle + vec3(6., 0., 0.5),
                [2.35, 2.25],
                1,
                0,
                false,
            );
            let pocket = knee + vec3(-10., -sign * 0.8, 2.5);
            self.tube(
                pocket - vec3(3., 0., 0.35),
                pocket + vec3(3., 0., 0.35),
                [2.24, 0.48],
                0,
                0,
                false,
            );
            self.tube(
                pocket - vec3(2.8, 0., -0.05),
                pocket - vec3(1., 0., -0.35),
                [2.29, 0.36],
                1,
                0,
                false,
            );
            for x in [-1.3, -0.4, 0.5, 1.4] {
                let ridge = knee + vec3(x, 0., 3.27 - x * 0.53);
                self.tube(
                    ridge - Vec3::Y * 1.7,
                    ridge + Vec3::Y * 1.7,
                    [0.19, 0.24],
                    1,
                    0,
                    false,
                );
            }
        }
        let (grip_lift, elbow_lift) = match seat {
            Seat::Bird(_) => (0., 0.),
            Seat::Apache => (0.65, 3.4),
            Seat::Hawk(_) => (1.8, 7.5),
        };
        self.hand(grip + Vec3::Z * grip_lift, false, elbow_lift);
        let collective = seat.collective();
        self.tube(
            collective - Vec3::X * 9.,
            collective + Vec3::X * 3.,
            [0.82, 0.82],
            3,
            self.bone + 1,
            false,
        );
        self.hand(collective, true, elbow_lift);
    }

    fn hand(&mut self, center: Vec3, left: bool, elbow_lift: f32) {
        let joint = self.bone + u32::from(left);
        let at = |x, y, z| center + if left { vec3(z, -y, x) } else { vec3(x, y, z) };
        let wrist = if left {
            at(0., -0.3, -2.)
        } else {
            at(-1.7, -1.85, -0.45)
        };
        let elbow = wrist
            + Vec3::Z * elbow_lift
            + if left {
                vec3(-13., -1., -2.)
            } else {
                vec3(-14.5, -7., -2.4)
            };
        self.tube(elbow, wrist, [2.05, 2.1], 0, joint, true);
        let shoulder = elbow
            + if left {
                vec3(-8., -2., 6.)
            } else {
                vec3(-13., -2., 5.)
            };
        self.tube(shoulder, elbow + Vec3::X * 1.6, [2.44, 2.48], 0, 0, false);
        let dir = (elbow - wrist).normalize();
        self.tube(
            wrist + dir * 2.6,
            wrist - dir * 1.2,
            [1.72, 1.73],
            1,
            joint,
            false,
        );
        self.tube(
            wrist + dir * 1.45,
            wrist + dir * 0.42,
            [1.8, 1.8],
            3,
            joint,
            false,
        );
        self.tube(wrist, at(0.72, -1.28, 0.), [1.02, 1.76], 1, joint, false);
        for i in 0..4 {
            let z = 1.29 - i as f32 * 0.86;
            let pad = if i == 3 { 0.41 } else { 0.47 };
            self.tube(
                at(-0.74, -1.52, z),
                at(1.38, -0.85, z),
                [pad, pad],
                1,
                joint,
                false,
            );
            self.tube(
                at(0.94, -1., z),
                at(1.53, 0.6, z),
                [pad, pad],
                1,
                joint,
                false,
            );
            self.tube(
                at(1.5, 0.34, z),
                at(0.32, 1.26, z),
                [pad, pad],
                3,
                joint,
                false,
            );
            self.tube(
                at(-0.55, -1.84, z),
                at(0.64, -1.66, z),
                [0.27, 0.32],
                3,
                joint,
                false,
            );
        }
        self.tube(
            at(-0.93, -1.53, 0.),
            at(-1.51, -0.46, 1.18),
            [0.72, 0.68],
            1,
            joint,
            false,
        );
        self.tube(
            at(-1.49, -0.85, 0.94),
            at(-1.35, 0.5, 1.92),
            [0.56, 0.54],
            1,
            joint,
            false,
        );
        self.tube(
            at(-1.39, 0.16, 1.77),
            at(-1., 0.89, 1.96),
            [0.47, 0.48],
            3,
            joint,
            false,
        );
    }
}
