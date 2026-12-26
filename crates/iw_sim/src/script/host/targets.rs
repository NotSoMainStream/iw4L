use super::args::{arg, float, optional, string, vector};
use super::natives::engine::entity_id;
use crate::SimWorld as World;
use crate::script::Namespace::Function;
use crate::script::host::registry::native_rows;
use crate::script::{NativeRegistry, Value};
use glam::Vec3;

const MAX_TARGETS: usize = 32;

#[derive(Clone, Debug)]
pub(crate) struct Target {
    pub entity: u64,
    offset: [f32; 3],
    material: Option<u8>,
    hidden: Vec<u32>,
}

pub(crate) fn show_markers(
    world: &World,
    clients: &mut [(crate::ClientId, crate::ClientSnapshotMeta)],
) {
    if world.round_script.engine.targets.is_empty() {
        return;
    }
    for (client, meta) in clients {
        let mut markers = markers(world, client.0).into_iter();
        for bank in [&mut meta.hud_current, &mut meta.hud_archival] {
            let room = hud_iw4::HUDELEM_BANK_CAPACITY.saturating_sub(bank.len());
            bank.extend(markers.by_ref().take(room));
        }
    }
}

fn markers(world: &World, client: u32) -> Vec<hud_iw4::HudElem> {
    let runtime = &world.round_script;
    let shown = runtime.engine.targets.iter().filter_map(|target| {
        let material = target
            .material
            .filter(|_| !target.hidden.contains(&client))?;
        let number = runtime.entities.get(&target.entity)?.number;
        let [x, y, z] = target.offset;
        Some(hud_iw4::HudElem {
            elem_type: hud_iw4::HE_TYPE_WAYPOINT,
            material_index: material.into(),
            target_ent_num: number,
            value: (hud_iw4::WAYPOINT_CONSTANT_SIZE | hud_iw4::WAYPOINT_HIDE_OFFSCREEN) as f32,
            x,
            y,
            z,
            ..crate::hudelem::default_hud_elem()
        })
    });
    shown.collect()
}

fn target<'a>(world: &'a mut World, args: &[Value]) -> Result<&'a mut Target, String> {
    let id = entity_id(world, arg(args, 0)?)?;
    let targets = &mut world.round_script.engine.targets;
    targets
        .iter_mut()
        .find(|target| target.entity == id)
        .ok_or_else(|| "entity is not a target".into())
}

fn show(world: &mut World, args: &[Value], shown: bool) -> Result<Value, String> {
    let player = entity_id(world, arg(args, 1)?)?;
    let client = world
        .round_script
        .player_client(player)
        .ok_or("target visibility needs a player")?;
    let target = target(world, args)?;
    target.hidden.retain(|hidden| *hidden != client);
    if !shown {
        target.hidden.push(client);
    }
    Ok(Value::Undefined)
}

fn on_screen(world: &mut World, args: &[Value]) -> Result<Option<(f32, f32)>, String> {
    let target = entity_id(world, arg(args, 0)?)?;
    let player = entity_id(world, arg(args, 1)?)?;
    let fov = float(args, 2)?;
    if !fov.is_finite() || fov <= 0.0 || fov >= 180.0 {
        return Err("invalid target field of view".into());
    }
    let client = world
        .round_script
        .player_client(player)
        .ok_or("target test needs a player")?;
    let offset = world
        .round_script
        .engine
        .targets
        .iter()
        .find(|row| row.entity == target)
        .map_or([0.0; 3], |row| row.offset);
    let Value::Vector(at) = super::players::entity_field(world, target, "origin") else {
        return Ok(None);
    };
    let Some(ps) = world.player(crate::ClientId(client)) else {
        return Ok(None);
    };
    let eye = Vec3::from_array(ps.origin) + Vec3::Z * ps.view_height_current;
    let delta = Vec3::from_array(at) + Vec3::from_array(offset) - eye;
    let (forward, right, up) = math_iw4::angle_vectors(ps.viewangles);
    let depth = delta.dot(Vec3::from_array(forward));
    if depth <= 0.0 {
        return Ok(None);
    }
    let scale = 320.0 / (fov.to_radians() * 0.5).tan() / depth;
    Ok(Some((
        delta.dot(Vec3::from_array(right)) * scale,
        delta.dot(Vec3::from_array(up)) * scale,
    )))
}

pub(crate) fn register(registry: &mut NativeRegistry) {
    native_rows!(registry;
        Function, "target_set" => |world, _, args| {
            let id = entity_id(world, arg(args, 0)?)?;
            let offset = optional(args, 1, vector)?.unwrap_or([0.0; 3]);
            let targets = &mut world.round_script.engine.targets;
            if let Some(target) = targets.iter_mut().find(|target| target.entity == id) {
                target.offset = offset;
            } else if targets.len() >= MAX_TARGETS {
                return Err("Maximum number of targets exceeded".into());
            } else {
                targets.push(Target {
                    entity: id,
                    offset,
                    material: None,
                    hidden: Vec::new(),
                });
            }
            Ok(Value::Undefined)
        },
        Function, "target_remove" => |world, _, args| {
            let id = entity_id(world, arg(args, 0)?)?;
            world.round_script.engine.targets.retain(|target| target.entity != id);
            Ok(Value::Undefined)
        },
        Function, "target_istarget" => |world, _, args| {
            let id = entity_id(world, arg(args, 0)?)?;
            let targets = &world.round_script.engine.targets;
            Ok(Value::Int(targets.iter().any(|target| target.entity == id).into()))
        },
        Function, "target_getarray" => |world, _, _| {
            let targets = world
                .round_script
                .engine
                .targets
                .iter()
                .map(|target| Value::Object(target.entity))
                .collect();
            super::arrays::new_array(world, targets)
        },
        Function, "target_isinrect" => |world, _, args| {
            let (width, height) = (float(args, 3)?, float(args, 4)?);
            let inside = on_screen(world, args)?
                .is_some_and(|(x, y)| x.abs() < width && y.abs() < height);
            Ok(Value::Int(inside.into()))
        },
        Function, "target_isincircle" => |world, _, args| {
            let radius = float(args, 3)?;
            let inside = on_screen(world, args)?
                .is_some_and(|(x, y)| x * x + y * y < radius * radius);
            Ok(Value::Int(inside.into()))
        },
        Function, "target_setshader" => |world, _, args| {
            let shader = string(args, 1)?;
            let material = world.hud_material_index(&shader);
            target(world, args)?.material = Some(material);
            Ok(Value::Undefined)
        },
        Function, "target_hidefromplayer" => |world, _, args| show(world, args, false),
        Function, "target_showtoplayer" => |world, _, args| show(world, args, true),
    );
}
