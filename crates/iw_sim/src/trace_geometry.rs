use crate::bullet_collision::LinkedBrushCollisionBrush;
use crate::entity_body::EntityBodyClip;
use crate::{AuthorityModelOwner, EntityCollisionCapabilities, SimBrush, SimContent};
use clipmap_iw4::trace::TraceShape;
use glam::Vec3;

const PLANE_EPSILON: f32 = 0.125;
const ROUNDING: f32 = 1.0;

#[derive(Debug)]
pub(crate) struct TraceGeometry {
    linked: Vec<Placed<LinkedBrushCollisionBrush>>,
    models: Vec<Placed<SimBrush>>,
    pub(crate) bodies: Vec<EntityBodyClip>,
}

#[derive(Debug)]
struct Placed<T> {
    owner: AuthorityModelOwner,
    bounds: Option<Bounds>,
    brush: T,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Bounds {
    mid: Vec3,
    half: Vec3,
}

impl TraceGeometry {
    pub(crate) fn of(content: &SimContent, rows: &[EntityCollisionCapabilities]) -> Self {
        let _span = perf::span!("trace_geometry", "iw4l.sim");
        let linked = rows
            .iter()
            .flat_map(|row| row.solid_brushes().iter().map(|brush| (row.owner, brush)))
            .map(|(owner, brush)| Placed {
                owner,
                bounds: linked_bounds(content, brush),
                brush: brush.clone(),
            })
            .collect();
        let models = rows
            .iter()
            .flat_map(|row| {
                crate::collision_scene::row_movement_brushes(row).map(|(bounds, brush)| Placed {
                    owner: row.owner,
                    bounds,
                    brush,
                })
            })
            .collect();
        Self {
            linked,
            models,
            bodies: crate::entity_body::collision_bodies(rows),
        }
    }

    pub(crate) fn linked<'a>(
        &'a self,
        sweep: Bounds,
        exclude: &'a [AuthorityModelOwner],
    ) -> impl Iterator<Item = &'a LinkedBrushCollisionBrush> {
        near(&self.linked, sweep, exclude)
    }

    pub(crate) fn models<'a>(
        &'a self,
        sweep: Bounds,
        exclude: &'a [AuthorityModelOwner],
    ) -> impl Iterator<Item = &'a SimBrush> {
        near(&self.models, sweep, exclude)
    }
}

fn near<'a, T>(
    rows: &'a [Placed<T>],
    sweep: Bounds,
    exclude: &'a [AuthorityModelOwner],
) -> impl Iterator<Item = &'a T> {
    rows.iter()
        .filter(move |row| {
            row.bounds.is_none_or(|bounds| sweep.meets(bounds)) && !exclude.contains(&row.owner)
        })
        .map(|row| &row.brush)
}

impl Bounds {
    /// Encloses every point at which a brush plane can stop the sweep,
    /// whichever way the brush is turned.
    pub(crate) fn of_sweep(input: movement_iw4::GroundTraceInput, shape: TraceShape) -> Self {
        let [start, end, mins, maxs] =
            [input.start, input.end, input.mins, input.maxs].map(Vec3::from_array);
        let body = match shape {
            TraceShape::Capsule => (maxs - mins) * 0.5,
            TraceShape::Box { half_size, .. } => Vec3::from_array(half_size),
        };
        let offset = (mins + maxs) * 0.5;
        let reach = (offset.length() + body.length() + PLANE_EPSILON) * 3f32.sqrt() + ROUNDING;
        Self {
            mid: (start + end) * 0.5,
            half: (end - start).abs() * 0.5 + Vec3::splat(reach),
        }
    }

    /// Only the six axial planes bound a brush; without all of them there is
    /// no box outside which it cannot be hit.
    fn of_brush(planes: &[[f32; 4]]) -> Option<Self> {
        let mut low = [None; 3];
        let mut high = [None; 3];
        for &[x, y, z, distance] in planes.get(..6)? {
            let normal = [x, y, z];
            let axis = normal.iter().position(|&v| v.abs() == 1.0)?;
            if (0..3).any(|other| other != axis && normal[other] != 0.0) {
                return None;
            }
            if normal[axis] > 0.0 {
                high[axis] = Some(distance);
            } else {
                low[axis] = Some(-distance);
            }
        }
        let low = Vec3::new(low[0]?, low[1]?, low[2]?);
        let high = Vec3::new(high[0]?, high[1]?, high[2]?);
        Some(Self::between(low, high))
    }

    pub(crate) fn of_model_brush(planes: &[[f32; 4]], world: glam::Mat4) -> Option<Self> {
        let local = Self::of_brush(planes)?;
        let axes = [world.x_axis, world.y_axis, world.z_axis].map(|axis| axis.truncate());
        let rigid = axes
            .iter()
            .all(|axis| (axis.length_squared() - 1.0).abs() < 1e-3)
            && axes[0].dot(axes[1]).abs() < 1e-3
            && axes[0].dot(axes[2]).abs() < 1e-3
            && axes[1].dot(axes[2]).abs() < 1e-3;
        rigid.then(|| local.turned(axes, world.w_axis.truncate()))
    }

    fn between(low: Vec3, high: Vec3) -> Self {
        Self {
            mid: (low + high) * 0.5,
            half: (high - low) * 0.5,
        }
    }

    fn turned(self, axes: [Vec3; 3], origin: Vec3) -> Self {
        let [x, y, z] = axes;
        Self {
            mid: origin + x * self.mid.x + y * self.mid.y + z * self.mid.z,
            half: x.abs() * self.half.x + y.abs() * self.half.y + z.abs() * self.half.z,
        }
    }

    fn union(self, other: Self) -> Self {
        Self::between(
            (self.mid - self.half).min(other.mid - other.half),
            (self.mid + self.half).max(other.mid + other.half),
        )
    }

    fn meets(self, other: Self) -> bool {
        !(self.mid - other.mid)
            .abs()
            .cmpgt(self.half + other.half)
            .any()
    }
}

fn linked_bounds(content: &SimContent, linked: &LinkedBrushCollisionBrush) -> Option<Bounds> {
    let model =
        clipmap_iw4::clip_handle_to_model(&content.clip_cmodels().models, linked.cmodel_handle)?;
    let first = model.first_brush as usize;
    let ids = content
        .clip_bsp()
        .leafbrushes
        .get(first..first + usize::from(model.num_brushes))?;
    let brushes = content.clip_brushes();
    let mut whole: Option<Bounds> = None;
    for brush in ids.iter().filter_map(|&id| brushes.get(usize::from(id))) {
        let bounds = Bounds::of_brush(&brush.planes)?;
        whole = Some(whole.map_or(bounds, |have| have.union(bounds)));
    }
    let axes = math_iw4::angles_to_axis(linked.angles).map(Vec3::from_array);
    Some(whole?.turned(axes, Vec3::from_array(linked.origin)))
}
