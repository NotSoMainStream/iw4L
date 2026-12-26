use crate::scene::{GfxScene, SCENE_VIEWMODEL_ENTNUM};
use dpvs_iw4::Bounds;
use lighting_iw4::dlight_hits_aabb;
use render_gpu::contracts::{FrameProduct, RetainedDrawItem, RetainedDrawKind};
use std::sync::Arc;

use super::FrameAssemblyInputs;
use crate::prepare::scene::world::WorldScene;

pub(crate) fn combined_light_types(map_types: &[u8], inputs: &FrameAssemblyInputs) -> Vec<u8> {
    let mut types = map_types.to_vec();
    if types.len() < inputs.map_light_n {
        types.resize(inputs.map_light_n, 0);
    }
    for light in inputs.primary_lights.iter().skip(inputs.map_light_n) {
        types.push(light.light_type);
    }
    types
}

fn posed_bounds(gfx: &GfxScene, entnum: u32) -> Option<Bounds> {
    gfx.scene_dobj(entnum)
        .and_then(|dobj| dobj.posed_bounds)
        .or_else(|| gfx.scene_model(entnum).and_then(|model| model.posed_bounds))
}

const CELL: f32 = 1024.0;
const GROUP: usize = 64;

#[derive(Clone, Copy, Debug)]
struct Receiver {
    draw: u32,
    bounds: Bounds,
}

#[derive(Debug)]
struct Group {
    mins: [f32; 3],
    maxs: [f32; 3],
    receivers: [usize; 2],
}

#[derive(Debug)]
pub(crate) struct StaticReceivers {
    root: Arc<FrameProduct>,
    surface_bounds: usize,
    receivers: Vec<Receiver>,
    groups: Vec<Group>,
}

impl StaticReceivers {
    pub(crate) fn matches(&self, root: &Arc<FrameProduct>, scene: &WorldScene) -> bool {
        Arc::ptr_eq(&self.root, root) && self.surface_bounds == surface_bounds(scene)
    }

    pub(crate) fn new(
        root: &Arc<FrameProduct>,
        scene: &WorldScene,
        world_run_surfs: &[u16],
    ) -> Self {
        let mut receivers = Vec::with_capacity(root.ordered_draws.len());
        for (draw, item) in root.ordered_draws.iter().enumerate() {
            each_static_bounds(item, scene, world_run_surfs, |bounds| {
                receivers.push(Receiver {
                    draw: draw as u32,
                    bounds: *bounds,
                });
                false
            });
        }
        receivers.sort_by_cached_key(|row| {
            let mid = row.bounds.mid();
            [0, 1, 2].map(|axis| (mid[axis] / CELL).floor() as i32)
        });
        let groups = receivers
            .chunks(GROUP)
            .enumerate()
            .map(|(index, rows)| {
                let mut mins = [f32::INFINITY; 3];
                let mut maxs = [f32::NEG_INFINITY; 3];
                for row in rows {
                    let (mid, half) = (row.bounds.mid(), row.bounds.half());
                    for axis in 0..3 {
                        mins[axis] = mins[axis].min(mid[axis] - half[axis]);
                        maxs[axis] = maxs[axis].max(mid[axis] + half[axis]);
                    }
                }
                let first = index * GROUP;
                Group {
                    mins,
                    maxs,
                    receivers: [first, first + rows.len()],
                }
            })
            .collect();
        Self {
            root: Arc::clone(root),
            surface_bounds: surface_bounds(scene),
            receivers,
            groups,
        }
    }

    pub(crate) fn lit(&self, origin: [f32; 3], radius: f32, out: &mut Vec<u32>) {
        out.clear();
        let reach = radius + 1.0;
        for group in &self.groups {
            if (0..3).any(|axis| {
                origin[axis] + reach < group.mins[axis] || origin[axis] - reach > group.maxs[axis]
            }) {
                continue;
            }
            let [first, end] = group.receivers;
            out.extend(
                self.receivers[first..end]
                    .iter()
                    .filter(|row| {
                        dlight_hits_aabb(origin, radius, row.bounds.mid(), row.bounds.half())
                    })
                    .map(|row| row.draw),
            );
        }
        out.sort_unstable();
        out.dedup();
    }
}

fn surface_bounds(scene: &WorldScene) -> usize {
    scene
        .cull
        .as_ref()
        .map_or(0, |cull| cull.static_surface_bounds.as_ptr() as usize)
}

fn each_static_bounds(
    draw: &RetainedDrawItem,
    scene: &WorldScene,
    world_run_surfs: &[u16],
    mut visit: impl FnMut(&Bounds) -> bool,
) -> bool {
    let Some(cull) = scene.cull.as_ref() else {
        return false;
    };
    match draw.kind {
        RetainedDrawKind::World {
            surf, run, run_off, ..
        } => (0..run.max(1)).any(|offset| {
            let member = if run <= 1 {
                Some(surf)
            } else {
                world_run_surfs
                    .get(run_off as usize + usize::from(offset))
                    .copied()
            };
            member
                .and_then(|member| cull.static_surface_bounds.get(usize::from(member)))
                .is_some_and(&mut visit)
        }),
        RetainedDrawKind::Smodel {
            placement,
            stream: Some(_),
            ..
        } => cull
            .dpvs
            .smodel_bounds
            .get(placement as usize)
            .is_some_and(visit),
        _ => false,
    }
}

pub(crate) fn dlight_receiver_keep(
    draw: &RetainedDrawItem,
    origin: [f32; 3],
    radius: f32,
    scene: Option<&WorldScene>,
    gfx: Option<&GfxScene>,
    world_run_surfs: &[u16],
) -> bool {
    match draw.kind {
        RetainedDrawKind::XModel { scene_entnum, .. } => {
            let Some(entnum) = scene_entnum else {
                return false;
            };
            if entnum == SCENE_VIEWMODEL_ENTNUM {
                return false;
            }
            let Some(gfx) = gfx else {
                return false;
            };
            posed_bounds(gfx, entnum)
                .is_some_and(|bounds| dlight_hits_aabb(origin, radius, bounds.mid(), bounds.half()))
        }
        _ => scene.is_some_and(|scene| {
            each_static_bounds(draw, scene, world_run_surfs, |bounds| {
                dlight_hits_aabb(origin, radius, bounds.mid(), bounds.half())
            })
        }),
    }
}
