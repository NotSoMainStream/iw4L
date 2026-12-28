use glam::{Mat4, Quat, Vec3, vec3};
use render_gpu::contracts::skinning::PackedSkinVertex;
use xmodel_runtime::{DObj, DObjPoseRequest, XAnimNodeId};

pub(in super::super) fn skin(dobj: &DObj, request: &DObjPoseRequest) -> Option<(f32, Vec<Mat4>)> {
    let mut fixed = request.clone();
    let tree = fixed.tree.as_mut()?;
    let (node, mut state, duration) = tree.states().iter().enumerate().find_map(|(i, s)| {
        let node = XAnimNodeId(i as u16);
        let clip = tree.leaf_clip(node)?;
        (clip.name == "bh_player_drop" && s.weight > 0.).then_some((node, *s, clip.duration()))
    })?;
    let left = (1. - state.time) * duration;
    state.time = 1. - 2.15 / duration;
    tree.set_state(node, state).ok()?;
    let mut pose = xmodel_runtime::pose_dobj(dobj, &fixed, Mat4::IDENTITY).ok()?;
    let find = |key: &str| dobj.bones.iter().position(|b| b.name == key);
    let mid = pose[find("j_mid_ri_1")?].w_axis.truncate();
    let anchor = mid + vec3(-1.01, 1.55, 0.);
    let local = Mat4::from_rotation_z(std::f32::consts::PI) * Mat4::from_translation(-anchor);
    for m in &mut pose {
        *m = local * *m;
    }
    for (side, s) in [("ri", 1.), ("le", -1.)] {
        let cuff = pose[find(&format!("j_wrist_{side}"))?].w_axis.truncate();
        let elbow = pose[find(&format!("j_elbow_{side}"))?].w_axis.truncate();
        let arm = elbow - cuff;
        let reach = |v: Vec3| {
            v + (arm * 0.58 - Vec3::Z * 2.6) * (v.dot(arm) / arm.length_squared().max(1.))
        };
        let extend = Mat4::from_cols(
            reach(Vec3::X).extend(0.),
            reach(Vec3::Y).extend(0.),
            reach(Vec3::Z).extend(0.),
            (cuff - reach(cuff)).extend(1.),
        );
        for (b, m) in dobj.bones.iter().zip(&mut pose) {
            if b.name.split('_').any(|p| p == side)
                && ["j_elbow", "j_shoulder", "j_slea", "j_slee", "j_wristtwist"]
                    .iter()
                    .any(|key| b.name.starts_with(key))
            {
                *m = extend * *m;
            }
        }
        let height = if s > 0. { 0. } else { -4.65 };
        let rest = |i: usize| dobj.bones[i].bind_world.w_axis.truncate();
        let up =
            rest(find(&format!("j_index_{side}_0"))?) - rest(find(&format!("j_pinky_{side}_0"))?);
        let basis = |along: Vec3, vertical: Vec3| {
            let x = along.normalize();
            let y = vertical.cross(x).normalize();
            glam::Mat3::from_cols(x, y, x.cross(y))
        };
        for (finger, h) in [
            ("index", 1.05),
            ("mid", 0.),
            ("ring", -1.02),
            ("pinky", -1.95),
        ] {
            let ids = [0, 1, 2].map(|i| find(&format!("j_{finger}_{side}_{i}")));
            let [Some(base), Some(joint), Some(end)] = ids else {
                continue;
            };
            let z = height + h;
            let a = vec3(0.91 * s, 1.77, z);
            let b = vec3(-0.95 * s, 1.52, z - 0.02);
            let c = vec3(-1.65 * s, 0.29, z - 0.13);
            let tip = vec3(0.56 * s, -1., -0.12);
            for (i, from, to, at) in [
                (base, base, b - a, a),
                (joint, joint, c - b, b),
                (end, joint, tip, c),
            ] {
                let src = basis(
                    rest(if from == base { joint } else { end }) - rest(from),
                    up,
                );
                let rot = basis(to, Vec3::Z) * src.transpose();
                pose[i] = Mat4::from_translation(at)
                    * Mat4::from_mat3(rot)
                    * Mat4::from_translation(-rest(i))
                    * dobj.bones[i].bind_world;
            }
        }
        let a = find(&format!("j_thumb_{side}_1"))?;
        let b = find(&format!("j_thumb_{side}_2"))?;
        let from = pose[b].w_axis.truncate() - pose[a].w_axis.truncate();
        let joint = vec3(1.43 * s, -1.40, height + 0.79);
        let tip = vec3(-0.18 * s, -1.90, height + 0.55);
        let turn = Quat::from_rotation_arc(from.normalize(), (tip - joint).normalize());
        pose[a] = Mat4::from_quat(turn) * pose[a];
        pose[a].w_axis = joint.extend(1.);
        pose[b] = Mat4::from_quat(Quat::from_rotation_z(-0.48 * s) * turn) * pose[b];
        pose[b].w_axis = tip.extend(1.);
    }
    Some((left, dobj.skin_matrices(&pose)))
}

pub(in super::super) fn fit(
    vertices: &mut [PackedSkinVertex],
    indices: &[u32],
    palette: &[[[f32; 4]; 4]],
    skel: &asset_model::ModelSkel,
) {
    let mut points = Vec::with_capacity(vertices.len());
    for v in vertices.iter_mut() {
        let mut m = Mat4::ZERO;
        let mut roles = [0.; 6];
        for (i, bone) in v.bones.iter().enumerate() {
            let weight = if i == 0 {
                1. - v.weights[1..].iter().sum::<f32>()
            } else {
                v.weights[i]
            };
            if weight <= 0. {
                continue;
            }
            let id = *bone as usize;
            let Some(matrix) = palette.get(id) else {
                continue;
            };
            m += Mat4::from_cols_array_2d(matrix) * weight;
            let name = &skel.bone_names[id];
            let side = if name.split('_').any(|p| p == "le") {
                3
            } else {
                0
            };
            let finger = if name.starts_with("j_thumb") {
                2
            } else if ["j_index_", "j_ring_", "j_pinky_", "j_mid_"]
                .iter()
                .any(|p| name.starts_with(p))
            {
                1
            } else {
                0
            };
            roles[side + finger] += weight;
        }
        let point = m.transform_point3(vec3(
            f32::from_bits(v.packed[0]),
            f32::from_bits(v.packed[1]),
            f32::from_bits(v.packed[2]),
        ));
        points.push(point);
        for j in [6, 7] {
            let n = Vec3::from_array(asset_model::unpack_unit_vec(v.packed[j]));
            v.packed[j] =
                fx_iw4::trail_pack_normal(m.transform_vector3(n).normalize_or_zero().to_array());
        }
        let side = if roles[3..].iter().sum::<f32>() > 0.5 {
            3
        } else {
            0
        };
        v.bones = [side as u32, side as u32 + 1, side as u32 + 2, 0];
        v.weights = [0., roles[side + 1], roles[side + 2], 0.];
    }
    for sample in (0..=12).chain([0]) {
        let step = sample as f32 / 12.;
        let bent = [1., -1.].map(|sign| [spread(sign, 1., step), spread(sign, -1., step)]);
        let transforms: Vec<_> = vertices
            .iter()
            .map(|v| {
                let [finger, thumb] = bent[(v.bones[0] / 3) as usize];
                let [_, a, b, _] = v.weights;
                Mat4::IDENTITY * (1. - a - b) + finger * a + thumb * b
            })
            .collect();
        for face in indices.as_chunks::<3>().0 {
            let ids = [face[0] as usize, face[1] as usize, face[2] as usize];
            let posed = ids.map(|i| transforms[i].transform_point3(points[i]).with_z(0.));
            let n = posed.into_iter().sum::<Vec3>().normalize_or_zero();
            for (i, p) in ids.into_iter().zip(posed) {
                let push = 1.175 - p.dot(n);
                if push > 0. {
                    points[i] += transforms[i].inverse().transform_vector3(n * push);
                }
            }
        }
    }
    for (v, p) in vertices.iter_mut().zip(points) {
        v.packed[..3].copy_from_slice(&p.to_array().map(f32::to_bits));
    }
}

pub(super) fn spread(sign: f32, side: f32, open: f32) -> Mat4 {
    let pivot = Vec3::X * (1.8 * sign);
    Mat4::from_translation(pivot + Vec3::Y * (side * open * 0.24))
        * Mat4::from_rotation_z(-sign * side * open * 0.73)
        * Mat4::from_translation(-pivot)
}
