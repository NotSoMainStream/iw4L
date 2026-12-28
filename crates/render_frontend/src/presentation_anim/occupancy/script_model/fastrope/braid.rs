use crate::presentation_anim::anim::xmodel_pose::PosedSmodelSurface;
use glam::{Vec3, vec3};
use render_gpu::contracts::skinning::PackedSkinVertex;
use std::f32::consts::TAU;

pub(super) const PERIOD: f32 = 40.;
const RINGS: usize = 912;
const SIDES: usize = 64;

fn weave(angle: f32, z: f32) -> (Vec3, f32) {
    let height = z * TAU / PERIOD;
    let a = angle + 0.035 * (height * 5.).sin();
    let phase = height * 24. + (a * 2.).cos() * 2.8 + 0.27 * (height * 6. + a).sin();
    let ridge = (0.5 + 0.5 * phase.cos()).sqrt();
    let fiber = (phase * 3. + 0.32 * (angle * 8.).sin()).cos();
    let r = 1.02 + 0.117 * ridge + 0.011 * fiber;
    (vec3(r * angle.cos(), r * angle.sin(), z), ridge)
}

pub(in super::super) fn mesh(
    rope: &asset_model::ModelSkel,
) -> Option<(PosedSmodelSurface, Vec<PackedSkinVertex>)> {
    let &(start, count) = rope.surface_vertex_ranges.first()?;
    let mut lo = [f32::MAX; 2];
    let mut hi = [f32::MIN; 2];
    for row in rope.packed_vertices.get(start..start.checked_add(count)?)? {
        let p =
            asset_model::unpack_packed_tex_coords(u32::from_le_bytes(row[20..24].try_into().ok()?));
        for j in 0..2 {
            lo[j] = lo[j].min(p[j]);
            hi[j] = hi[j].max(p[j]);
        }
    }
    if count == 0 {
        return None;
    }
    let mut vertices = Vec::with_capacity((RINGS + 1) * (SIDES + 1));
    let mut indices = Vec::with_capacity(RINGS * SIDES * 6);
    for i in 0..=RINGS {
        let z = (i as f32 / RINGS as f32 * 2. - 1.5) * PERIOD;
        for j in 0..=SIDES {
            let across = j as f32 / SIDES as f32;
            let angle = TAU * (across + 0.25);
            let (p, ridge) = weave(angle, z);
            let tangent = (weave(angle + 0.015, z).0 - weave(angle - 0.015, z).0).normalize();
            let up = weave(angle, z + 0.02).0 - weave(angle, z - 0.02).0;
            let normal = tangent.cross(up).normalize();
            let light = (170. + 85. * ridge) as u8;
            let length = z / PERIOD;
            let strip = |i: usize| lo[i] + (hi[i] - lo[i]) * (0.03 + across * 0.94);
            let (u, v) = if hi[0] - lo[0] > hi[1] - lo[1] {
                (length, strip(1))
            } else {
                (strip(0), length)
            };
            let raw = fx_iw4::pack_code_mesh_vertex_signed(
                p.to_array(),
                [light, light, light, 255],
                fx_iw4::trail_pack_texcoord(u, v),
                fx_iw4::trail_pack_normal(normal.to_array()),
                fx_iw4::trail_pack_normal(up.normalize().to_array()),
                1.,
            );
            vertices.push(PackedSkinVertex {
                packed: bytemuck::cast(raw),
                bones: [6, 0, 0, 0],
                weights: [0.; 4],
            });
            if i < RINGS && j < SIDES {
                let k = (i * (SIDES + 1) + j) as u32;
                let n = k + SIDES as u32 + 1;
                indices.extend([k, n, k + 1, n, n + 1, k + 1]);
            }
        }
    }
    Some((
        PosedSmodelSurface {
            surface_index: 0,
            vert_n: vertices.len(),
            indices,
            packed_vertices: vertices.iter().map(|v| bytemuck::cast(v.packed)).collect(),
        },
        vertices,
    ))
}
