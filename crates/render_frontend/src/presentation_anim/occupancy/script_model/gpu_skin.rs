use super::*;
use crate::presentation_anim::anim::xmodel_pose::{
    PosedSmodelSurface, SkinSurfaceLayout, build_skin_layout, packed_skin_shape,
    script_model_surfaces,
};
use render_gpu::contracts::skinning::{PackedSkinShape, SkinVertexRange};
use std::sync::Arc;

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct ModelKey {
    hands: Option<String>,
    braid: bool,
    seat: Option<pilot::Seat>,
    name: String,
    lod: Option<u8>,
    surfaces: Vec<u8>,
}

pub(super) struct Geometry {
    pub seat: Option<pilot::Seat>,
    pub pilot: Vec<pilot::Rig>,
    pub id: u64,
    pub surfaces: Arc<[PosedSmodelSurface]>,
    pub authored: Arc<[Option<assets::MaterialIndex>]>,
    pub parts: Vec<Surface>,
}

pub(super) struct Surface {
    pub controls: bool,
    pub model: usize,
    pub shape: Arc<PackedSkinShape>,
    pub ranges: Arc<[SkinVertexRange]>,
}

pub(super) struct Pose {
    pub geometry: Arc<Geometry>,
    pub slide_left: Option<f32>,
    pub palettes: Vec<Arc<[[[f32; 4]; 4]]>>,
    pub gaze_pose: Option<xmodel_runtime::ActorGazePose>,
}

#[derive(Default)]
pub(crate) struct Cache {
    geometries: HashMap<Vec<ModelKey>, Arc<Geometry>>,
}

impl Cache {
    pub fn clear(&mut self) {
        self.geometries.clear();
    }
    pub fn prune(&mut self) {
        self.geometries
            .retain(|_, value| Arc::strong_count(value) > 1);
    }
}

pub(super) struct PrecomputedPose {
    signature: Vec<ModelKey>,
    slide_left: Option<f32>,
    palettes: Vec<Arc<[[[f32; 4]; 4]]>>,
    gaze_pose: Option<xmodel_runtime::ActorGazePose>,
}

impl PrecomputedPose {
    pub(super) fn set_seat(&mut self, seat: Option<pilot::Seat>, hands: Option<&str>) {
        if let Some(first) = self.signature.first_mut() {
            first.seat = seat;
            first.hands = seat.and(hands).map(str::to_owned);
        }
    }
}

pub(super) fn precompute_pose(
    skels: &[&asset_model::ModelSkel],
    keys: &[&str],
    dobj: &xmodel_runtime::DObj,
    request: &xmodel_runtime::DObjPoseRequest,
    gaze: Option<(&xmodel_runtime::ActorGazePose, &[Mat4])>,
    camera_lods: &[Option<u8>],
    entries: &[dpvs_iw4::SceneEntSkinEntry],
) -> Option<PrecomputedPose> {
    let grip = keys
        .first()
        .filter(|k| k.starts_with("viewhands_player_"))
        .and_then(|_| fastrope::skin(dobj, request));
    let slide_left = grip.as_ref().map(|g| g.0);
    let skin = if let Some((_, grip)) = grip {
        grip
    } else {
        match gaze {
            Some((_, bones)) => dobj.skin_matrices(bones),
            None => super::script_skin_matrices(dobj, request, keys)?,
        }
    };
    let signature: Vec<_> = skels
        .iter()
        .enumerate()
        .map(|(model, skel)| {
            let lod = camera_lods.get(model).copied().flatten();
            let mut flags = vec![0; skel.surface_vertex_ranges.len()];
            if let Some(lod) = lod {
                for surface in skel.surfaces_for_lod(lod) {
                    let visible = dobj.surface_visible(
                        model,
                        &skel.surface_part_bits[surface],
                        &request.hide_part_bits,
                    ) && dpvs_iw4::SceneEntSkinEntry::stream_draws(
                        entries,
                        model as u16,
                        lod_local_surface(skel, lod, surface) as u16,
                    );
                    flags[surface] = u8::from(visible)
                        | (u8::from(stream_lod_surface_rigid(
                            skel,
                            lod,
                            entries,
                            model as u16,
                            surface,
                        )) << 1);
                }
            }
            ModelKey {
                braid: slide_left.is_some(),
                seat: None,
                hands: None,
                name: keys.get(model).copied().unwrap_or(&skel.name).into(),
                lod,
                surfaces: flags,
            }
        })
        .collect();
    let palettes: Vec<_> = dobj
        .models
        .iter()
        .map(|model| {
            let end = model.base.checked_add(model.bone_count)?;
            let slice = skin.get(model.base..end)?;
            Some(if slice.is_empty() {
                Arc::from([Mat4::IDENTITY.to_cols_array_2d()])
            } else {
                slice
                    .iter()
                    .map(Mat4::to_cols_array_2d)
                    .collect::<Arc<[_]>>()
            })
        })
        .collect::<Option<_>>()?;
    Some(PrecomputedPose {
        slide_left,
        signature,
        palettes,
        gaze_pose: gaze.map(|(pose, _)| *pose),
    })
}

pub(super) fn finish_pose(
    cache: &mut Cache,
    catalog: &asset_world::MapXModelSceneCatalog,
    skels: &[&asset_model::ModelSkel],
    dobj: &xmodel_runtime::DObj,
    pre: PrecomputedPose,
) -> Option<Pose> {
    let geometry = if let Some(found) = cache.geometries.get(&pre.signature) {
        Arc::clone(found)
    } else {
        let geometry = Arc::new(build_geometry(
            catalog,
            skels,
            &pre.signature,
            &pre.palettes,
        )?);
        cache
            .geometries
            .insert(pre.signature, Arc::clone(&geometry));
        geometry
    };
    for (part, surface) in geometry.parts.iter().zip(geometry.surfaces.iter()) {
        let drawn = !surface.indices.is_empty();
        let capacity = if let Some(index) = part.model.checked_sub(skels.len()) {
            geometry.pilot.get(index)?.len()
        } else {
            dobj.models.get(part.model)?.bone_count + if part.controls { pilot::BONES } else { 0 }
        };
        if drawn && part.shape.required_bones() > capacity {
            return None;
        }
    }
    Some(Pose {
        slide_left: pre.slide_left,
        geometry,
        palettes: pre.palettes,
        gaze_pose: pre.gaze_pose,
    })
}

fn build_geometry(
    catalog: &asset_world::MapXModelSceneCatalog,
    skels: &[&asset_model::ModelSkel],
    keys: &[ModelKey],
    palettes: &[Arc<[[[f32; 4]; 4]]>],
) -> Option<Geometry> {
    let braid = keys.first().is_some_and(|k| k.braid);
    let mut surfaces = Vec::new();
    let mut authored = Vec::new();
    let mut parts = Vec::new();
    let seat = keys.first().and_then(|key| key.seat);
    let soldier = match seat {
        Some(seat) => pilot::Rig::select(catalog, seat, keys[0].hands.as_deref()),
        None => Vec::new(),
    };
    let extra: Vec<_> = soldier
        .iter()
        .map(|(name, skel, _)| {
            (
                *skel,
                ModelKey {
                    hands: None,
                    braid: false,
                    name: name.clone(),
                    lod: Some(0),
                    seat: None,
                    surfaces: Vec::new(),
                },
            )
        })
        .collect();
    for (model, (skel, key)) in skels
        .iter()
        .copied()
        .zip(keys)
        .chain(extra.iter().map(|(skel, key)| (*skel, key)))
        .enumerate()
    {
        let Some(lod) = key.lod else {
            continue;
        };
        if skel.surfaces_for_lod(lod).is_empty() {
            continue;
        }
        if skel.packed_vertices.len() != skel.positions.len() {
            return None;
        }
        let visible = |surface: usize| key.surfaces.get(surface).is_none_or(|flags| flags & 1 != 0);
        let first_surface = skel.surfaces_for_lod(lod).start;
        let mut posed = script_model_surfaces(skel, lod, |local| visible(first_surface + local))?;
        let mut layout = build_skin_layout(skel, lod, |_| true)?;
        // The legacy whole-mesh form has one implicit surface.
        if layout.surfaces.is_empty() && !skel.positions.is_empty() {
            layout.surfaces.push(SkinSurfaceLayout {
                surface_index: 0,
                src_first_vertex: 0,
                dest_first_vertex: 0,
                vertex_count: skel.positions.len(),
                index_start: 0,
                index_count: skel.indices.len() as u32,
                visible: true,
            });
        }
        let shape = packed_skin_shape(skel, lod, &layout, |_| false);
        for surface in &mut posed {
            let range = layout
                .surfaces
                .iter()
                .find(|row| row.surface_index == surface.surface_index)?;
            let vertices = shape
                .vertices()
                .get(range.dest_first_vertex..range.dest_first_vertex + range.vertex_count)?;
            let mut vertices = vertices.to_vec();
            if let Some(index) = model.checked_sub(skels.len()) {
                let (_, _, rig) = soldier.get(index)?;
                rig.trim(surface, &mut vertices);
            }
            let controls = key.seat.is_some_and(|seat| {
                pilot::fit(seat, surface, &mut vertices, skel.bones.len() as u32)
            });
            if key.braid {
                fastrope::fit(&mut vertices, &surface.indices, &palettes[model], skel);
                surface.packed_vertices =
                    vertices.iter().map(|v| bytemuck::cast(v.packed)).collect();
            }
            let shape = PackedSkinShape::new(vertices);
            let rigid = key
                .surfaces
                .get(surface.surface_index)
                .is_some_and(|flags| flags & 2 != 0);
            parts.push(Surface {
                controls,
                model,
                shape,
                ranges: vec![SkinVertexRange {
                    start: 0,
                    count: surface.vert_n as u32,
                    rigid: rigid && !controls && !key.braid,
                }]
                .into(),
            });
            authored.push(catalog.surface_material(
                &asset_world::MapXModelAssetKey(key.name.clone()),
                surface.surface_index,
            ));
        }
        surfaces.extend(posed);
    }
    if braid {
        let asset_world::MapXModelSceneAsset::Captured { skel: rope, .. } =
            catalog.get_name("rope_test_ri")?
        else {
            return None;
        };
        let (surface, vertices) = fastrope::mesh(rope)?;
        parts.push(Surface {
            controls: false,
            model: 0,
            shape: PackedSkinShape::new(vertices),
            ranges: vec![SkinVertexRange {
                start: 0,
                count: surface.vert_n as u32,
                rigid: false,
            }]
            .into(),
        });
        authored.push(
            catalog.surface_material(&asset_world::MapXModelAssetKey("rope_test_ri".into()), 0),
        );
        surfaces.push(surface);
    }
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let id = NEXT
        .try_update(
            std::sync::atomic::Ordering::Relaxed,
            std::sync::atomic::Ordering::Relaxed,
            |n| n.checked_add(1),
        )
        .expect("script geometry identity exhausted");
    Some(Geometry {
        seat,
        pilot: soldier.into_iter().map(|(_, _, rig)| rig).collect(),
        id,
        surfaces: surfaces.into(),
        authored: authored.into(),
        parts,
    })
}
