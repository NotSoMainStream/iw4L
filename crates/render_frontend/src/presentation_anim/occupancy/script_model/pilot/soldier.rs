use super::{Arc, Controls, Mat4, PackedSkinVertex, PosedSmodelSurface, Quat, Seat, Vec3, vec3};
use asset_model::ModelSkel;
use asset_world::{MapXModelSceneAsset, MapXModelSceneCatalog};
use glam::Mat3;
use std::collections::HashMap;

pub(in super::super) struct Rig {
    seat: Seat,
    belt: f32,
    bind: Vec<Mat4>,
    groups: Vec<Group>,
    elbows: [Vec3; 2],
    wrists: [Vec3; 2],
}

#[derive(Clone, Copy)]
enum Group {
    Hidden,
    Waist,
    Leg,
    Arm,
    Forearm(usize),
    Hand(usize),
}

fn root(piece: &mut [usize], mut i: usize) -> usize {
    while piece[i] != i {
        piece[i] = piece[piece[i]];
        i = piece[i];
    }
    i
}

fn segment(a: Vec3, b: Vec3, start: Vec3, end: Vec3) -> Mat4 {
    let from = b - a;
    let to = end - start;
    let axis = from.normalize();
    let turn = Quat::from_rotation_arc(axis, to.normalize());
    let scale = to.length() / from.length();
    let along = axis * (scale - 1.);
    let stretch = Mat3::IDENTITY + Mat3::from_cols(along * axis.x, along * axis.y, along * axis.z);
    let linear = Mat3::from_quat(turn) * stretch;
    Mat4::from_mat3_translation(linear, start - linear * a)
}

impl Rig {
    pub(in super::super) fn select<'a>(
        catalog: &'a MapXModelSceneCatalog,
        seat: Seat,
        preferred: Option<&str>,
    ) -> Vec<(String, &'a ModelSkel, Self)> {
        let mut selected: Vec<(String, &ModelSkel, Self)> = Vec::new();
        for arms in [true, false] {
            let mut choices: Vec<_> = catalog
                .iter()
                .filter_map(|(key, asset)| {
                    let MapXModelSceneAsset::Captured { skel, .. } = asset else {
                        return None;
                    };
                    let name = key.0.rsplit('/').next()?;
                    if arms {
                        if !name.starts_with("viewhands_") && name != "viewmodel_base_viewhands" {
                            return None;
                        }
                    } else if !(name.starts_with("mp_body_") || name.starts_with("body_"))
                        || ["ghillie", "civ_", "drone", "dead", "corpse"]
                            .iter()
                            .any(|s| name.contains(s))
                    {
                        return None;
                    }
                    let uniform = selected.first().map_or(0, |(hands, ..)| {
                        let hands = hands.rsplit('/').next().unwrap_or(hands);
                        hands
                            .split('_')
                            .skip(1)
                            .filter(|word| name.split('_').any(|part| part == *word))
                            .count()
                    });
                    let rank = (
                        Some(name) == preferred,
                        uniform,
                        name.contains("pilot"),
                        name.contains("us_army")
                            || name.contains("tf141")
                            || name.contains("ranger"),
                        name.contains("assault"),
                        skel.positions.len(),
                    );
                    Some((rank, key, skel.as_ref()))
                })
                .collect();
            choices.sort_by_key(|row| std::cmp::Reverse(row.0));
            if let Some(part) = choices.into_iter().find_map(|(_, key, skel)| {
                if skel.positions.len() != skel.packed_vertices.len()
                    || skel.surfaces_for_lod(0).is_empty()
                    || skel
                        .surfaces_for_lod(0)
                        .any(|i| catalog.surface_material(key, i).is_none())
                {
                    return None;
                }
                Some((
                    key.0.clone(),
                    skel,
                    Self::new(skel, seat, arms, selected.is_empty())?,
                ))
            }) {
                selected.push(part);
            }
        }
        selected
    }

    fn new(skel: &ModelSkel, seat: Seat, arms: bool, include_arms: bool) -> Option<Self> {
        if skel.bones.len() != skel.bone_names.len() {
            return None;
        }
        let bone = |name: &str| skel.bone_names.iter().position(|n| n == name);
        let pos = |i: usize| Vec3::from_array(skel.bones[i].trans);
        let root = if arms {
            Vec3::ZERO
        } else {
            pos(bone("j_mainroot")?)
        };
        let (height, lift, bend) = match seat {
            Seat::Bird(_) => (-10., 0., -2.),
            Seat::Apache => (-3.1, 0.7, 1.),
            Seat::Hawk(_) => (-1., 1.8, 4.5),
        };
        let lap = seat.grip()
            + vec3(
                if seat == Seat::Apache { -19. } else { -24. },
                0.,
                height - 2.,
            );

        let mut rig = Self {
            seat,
            belt: root.z,
            bind: vec![Mat4::from_translation(lap - root); skel.bones.len()],
            groups: vec![Group::Hidden; skel.bones.len()],
            elbows: [Vec3::ZERO; 2],
            wrists: [Vec3::ZERO; 2],
        };
        for name in ["pelvis", "j_mainroot", "torso_stabilizer", "j_spinelower"] {
            if let Some(i) = bone(name) {
                rig.groups[i] = Group::Waist;
            }
        }
        for (side, suffix) in ["ri", "le"].into_iter().enumerate() {
            let left = side == 1;
            let sign = if left { 1. } else { -1. };
            let joint = |part: &str| bone(&format!("j_{part}_{suffix}"));
            if !arms {
                let hip = pos(joint("hip")?);
                let knee = pos(joint("knee")?);
                let ankle = pos(joint("ankle")?);
                let thigh = lap + hip - root;
                let pad = seat.grip() + vec3(-2., sign * 6.8, height);
                let boot = pad + vec3(6., sign, -13.);
                let upper_leg = segment(hip, knee, thigh, pad);
                let lower_leg = segment(knee, ankle, pad, boot);
                for (i, name) in skel.bone_names.iter().enumerate() {
                    if !name.ends_with(suffix) {
                        continue;
                    }
                    let m = if name.starts_with("j_hip") || name.starts_with("j_kneebuldgeup") {
                        upper_leg
                    } else if name.starts_with("j_knee") {
                        lower_leg
                    } else if name.starts_with("j_ankle") || name.starts_with("j_ball") {
                        Mat4::from_translation(boot - ankle)
                    } else {
                        continue;
                    };
                    rig.bind[i] = m;
                    rig.groups[i] = Group::Leg;
                }
            }
            if !include_arms {
                continue;
            }
            let shoulder = pos(joint("shoulder")?);
            let elbow = pos(joint("elbow")?);
            let wrist = pos(joint("wrist")?);
            let digit = |name: &str, n: usize| {
                bone(&format!("j_{name}_{suffix}_{}", n - usize::from(arms)))
            };
            let index = pos(digit("index", 1)?);
            let pinky = pos(digit("pinky", 1)?);
            let knuckles = (index + pinky) * 0.5;
            let z = (index - pinky).normalize();
            let y = z.cross(knuckles - wrist).normalize();
            let x = y.cross(z);
            let origin = if left {
                seat.collective()
            } else {
                seat.grip() + Vec3::Z * lift
            };
            let basis = if left {
                let lever = seat.lever();
                let back = (Vec3::Y * 0.8 + lever.cross(Vec3::Y) * 0.6).normalize();
                Mat3::from_axis_angle(back, -0.4) * Mat3::from_cols(back.cross(lever), back, lever)
            } else {
                Mat3::IDENTITY
            };
            let at = |x, y, z| origin + basis * vec3(x, y, z);
            let rotation = basis * Mat3::from_cols(x, y, z).transpose();
            let palm = Mat4::from_mat3_translation(
                rotation,
                at(0.68, sign * 1.34, 0.) - rotation * knuckles,
            );
            let cuff = palm.transform_point3(wrist);
            let reach = if matches!(seat, Seat::Hawk(_)) {
                4.
            } else {
                0.5
            };
            let hinge = cuff
                + if left {
                    vec3(-9.5, reach, 6.)
                } else {
                    vec3(-12.8, -7., bend + 0.8)
                };
            rig.elbows[side] = hinge;
            rig.wrists[side] = cuff;
            let upper = if left {
                vec3(-5., -reach, 11.)
            } else {
                vec3(-14., -0.8, 5.)
            };
            let upper_arm = segment(shoulder, elbow, hinge + upper, hinge);
            let forearm = segment(elbow, wrist, hinge, cuff);
            for (i, name) in skel.bone_names.iter().enumerate() {
                if !name.split('_').any(|part| part == suffix) {
                    continue;
                }
                let (matrix, group) = if name.starts_with("j_shoulder") {
                    (upper_arm, Group::Arm)
                } else if name.starts_with("j_elbow")
                    || name.starts_with("j_wristtwist")
                    || name.starts_with("j_sleave")
                    || name.starts_with("j_sleeve")
                {
                    (forearm, Group::Forearm(side))
                } else if name.starts_with("j_wrist")
                    || name.contains("palm")
                    || name.starts_with("j_webbing")
                {
                    (palm, Group::Hand(side))
                } else {
                    continue;
                };
                rig.bind[i] = matrix;
                rig.groups[i] = group;
            }
            for (k, finger) in ["index", "mid", "ring", "pinky", "thumb"]
                .into_iter()
                .enumerate()
            {
                let first = digit(finger, 1)?;
                let second = digit(finger, 2)?;
                let third = digit(finger, 3)?;
                let a = palm.transform_point3(pos(first));
                let depth = (a - origin).dot(basis.z_axis);
                let (b, c, tip) = if k == 4 {
                    (
                        at(-1.63, sign * 0.28, 1.28),
                        at(-1.38, -sign * 0.64, 1.92),
                        at(-0.58, -sign * 1.10, 2.08),
                    )
                } else {
                    (
                        at(1.5, sign * 0.28, depth),
                        at(1.12, -sign * 0.84, depth),
                        at(0.33, -sign * 1.32, depth),
                    )
                };
                let m1 = segment(pos(first), pos(second), a, b);
                let m2 = segment(pos(second), pos(third), b, c);
                let m3 = Mat4::from_translation(c)
                    * Mat4::from_quat(Quat::from_rotation_arc(
                        (c - b).normalize(),
                        (tip - c).normalize(),
                    ))
                    * Mat4::from_translation(-c)
                    * m2;
                for (i, matrix) in [(first, m1), (second, m2), (third, m3)] {
                    rig.bind[i] = matrix;
                    rig.groups[i] = Group::Hand(side);
                }
            }
        }
        rig.bind.iter().all(|m| m.is_finite()).then_some(rig)
    }

    pub(in super::super) fn len(&self) -> usize {
        self.bind.len()
    }

    pub(in super::super) fn trim(
        &self,
        surface: &mut PosedSmodelSurface,
        vertices: &mut [PackedSkinVertex],
    ) {
        for v in vertices.iter_mut() {
            let primary = v.bones[0] as usize;
            if matches!(
                self.groups.get(primary),
                Some(Group::Arm | Group::Forearm(_) | Group::Hand(_))
            ) {
                for k in 1..4 {
                    if !matches!(
                        self.groups.get(v.bones[k] as usize),
                        Some(Group::Arm | Group::Forearm(_) | Group::Hand(_))
                    ) {
                        v.weights[k] = 0.;
                    }
                }
            }
        }
        let mut points = HashMap::new();
        let mut piece: Vec<usize> = vertices
            .iter()
            .enumerate()
            .map(|(i, v)| {
                *points
                    .entry([v.packed[0], v.packed[1], v.packed[2]])
                    .or_insert(i)
            })
            .collect();
        for tri in surface.indices.as_chunks::<3>().0 {
            let [a, b, c] = tri.map(|i| root(&mut piece, i as usize));
            piece[b] = a;
            let c = root(&mut piece, c);
            piece[c] = a;
        }
        let mut legs = vec![false; vertices.len()];
        for (i, v) in vertices.iter().enumerate() {
            if matches!(self.groups.get(v.bones[0] as usize), Some(Group::Leg)) {
                legs[root(&mut piece, i)] = true;
            }
        }
        let mut kept = 0;
        for i in (0..surface.indices.len()).step_by(3) {
            let tri = &surface.indices[i..i + 3];
            if tri.iter().all(
                |&j| match self.groups.get(vertices[j as usize].bones[0] as usize) {
                    Some(Group::Waist) => {
                        f32::from_bits(vertices[j as usize].packed[2]) < self.belt
                            && legs[root(&mut piece, j as usize)]
                    }
                    Some(Group::Leg | Group::Arm | Group::Forearm(_) | Group::Hand(_)) => true,
                    _ => false,
                },
            ) {
                surface.indices.copy_within(i..i + 3, kept);
                kept += 3;
            }
        }
        surface.indices.truncate(kept);
    }

    pub(in super::super) fn pose(&self, controls: &Controls) -> Arc<[[[f32; 4]; 4]]> {
        if self.elbows == self.wrists {
            return self.bind.iter().map(Mat4::to_cols_array_2d).collect();
        }
        let hands = controls.movement(self.seat);
        let arms = [0, 1].map(|i| {
            segment(
                self.elbows[i],
                self.wrists[i],
                self.elbows[i],
                hands[i].transform_point3(self.wrists[i]),
            )
        });
        self.bind
            .iter()
            .zip(&self.groups)
            .map(|(&matrix, group)| {
                match *group {
                    Group::Forearm(i) => arms[i] * matrix,
                    Group::Hand(i) => hands[i] * matrix,
                    _ => matrix,
                }
                .to_cols_array_2d()
            })
            .collect()
    }
}
