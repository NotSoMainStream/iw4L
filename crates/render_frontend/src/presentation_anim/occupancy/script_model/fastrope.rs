use glam::{Mat4, Quat, Vec3};
use xmodel_runtime::{DObj, DObjPoseRequest, XAnimNodeId};

fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

pub(super) fn pose(dobj: &DObj, request: &DObjPoseRequest, bones: &mut [Mat4]) {
    let Some(tree) = &request.tree else { return };
    let Some(left) = tree.states().iter().enumerate().find_map(|(i, state)| {
        if state.weight <= 0. {
            return None;
        }
        let clip = tree.leaf_clip(XAnimNodeId(i as u16))?;
        (clip.name == "bh_player_drop").then(|| (1. - state.time) * clip.duration())
    }) else {
        return;
    };
    let find = |name: &str| dobj.bones.iter().position(|b| b.name == name);
    let (Some(high), Some(low)) = (find("j_mid_ri_1"), find("j_mid_le_1")) else {
        return;
    };
    let axis = (bones[high].w_axis - bones[low].w_axis)
        .truncate()
        .normalize_or_zero();
    if axis == Vec3::ZERO {
        return;
    }
    for (side, sign, delay) in [("ri", 1., 0.), ("le", -1., 0.16)] {
        let Some(wrist) = find(&format!("j_wrist_{side}")) else {
            continue;
        };
        let Some(elbow) = find(&format!("j_elbow_{side}")) else {
            continue;
        };
        let cuff = bones[wrist].w_axis.truncate();
        let forearm = bones[elbow].w_axis.truncate() - cuff;
        let palm = bones[if sign > 0. { high } else { low }].w_axis.truncate();
        let out = (cuff - palm)
            .reject_from_normalized(axis)
            .normalize_or_zero();
        let reach = ease((3.94 - delay - left) / 0.47);
        let release = ease((0.72 + delay - left) / 0.49);
        let grip = reach * (1. - release);
        let separate = 1. - grip;
        let open = 1. - ease((3.68 - delay - left) / 0.29) * ease((left - 0.59 - delay) / 0.28);
        let load = ease(1. - (left - 3.25).abs() / 0.29) + ease(1. - (left - 1.04).abs() / 0.43);
        let slide = (left * 6. + sign).sin();
        let shift = out * (separate * 12. + grip * 0.16 * slide)
            + axis * (grip * (sign * (0.58 - 0.45 * load) + 0.29 * slide) - 16. * separate);
        let twist = Quat::from_axis_angle(
            axis,
            sign * (0.44 * separate + grip * (0.06 * slide + 0.09 * load)),
        );
        let turn = Mat4::from_rotation_translation(twist, palm + shift - twist * palm);
        let extend = |v: Vec3| {
            v + (forearm * 0.55 - axis * 2.5) * (v.dot(forearm) / forearm.length_squared().max(1.))
        };
        let sleeve_turn = turn
            * Mat4::from_cols(
                extend(Vec3::X).extend(0.),
                extend(Vec3::Y).extend(0.),
                extend(Vec3::Z).extend(0.),
                (cuff - extend(cuff)).extend(1.),
            );
        for (bone, pose) in dobj.bones.iter().zip(bones.iter_mut()) {
            if !bone.name.split('_').any(|part| part == side) {
                continue;
            }
            let sleeve = bone.name.starts_with("j_elbow")
                || bone.name.starts_with("j_shoulder")
                || bone.name.starts_with("j_wristtwist")
                || bone.name.starts_with("j_slea")
                || bone.name.starts_with("j_slee");
            *pose = if sleeve { sleeve_turn } else { turn } * *pose;
        }
        for finger in ["index", "mid", "ring", "pinky", "thumb"] {
            let joints = [0, 1, 2].map(|i| find(&format!("j_{finger}_{side}_{i}")));
            let [Some(base), Some(mid), Some(tip)] = joints else {
                continue;
            };
            let origin = bones[base].w_axis.truncate();
            let first = bones[mid].w_axis.truncate() - origin;
            let second = bones[tip].w_axis.truncate() - bones[mid].w_axis.truncate();
            let hinge = first.cross(second).normalize_or_zero();
            if hinge == Vec3::ZERO {
                continue;
            }
            let amount = (0.10 * load - 0.45 * open) * if finger == "thumb" { 0.55 } else { 1. };
            let curl = Quat::from_axis_angle(hinge, amount);
            let bend = Mat4::from_rotation_translation(curl, origin - curl * origin);
            for i in [base, mid, tip] {
                bones[i] = bend * bones[i];
            }
        }
    }
}
