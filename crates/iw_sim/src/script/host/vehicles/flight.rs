use super::*;
use crate::script::host::players::{self, LinkView, PlayerLink};
use glam::Vec3;
use playerstate_iw4::buttons;

const CRUISE_SPEED: f32 = 60.0 * MPH;
const BOOST_SPEED: f32 = 90.0 * MPH;
const CLIMB_SPEED: f32 = 480.0;
const ACCEL: f32 = 520.0;
const CLIMB_ACCEL: f32 = 640.0;
const UNPILOTED_SINK: f32 = 160.0;
const YAW_LIMITS: [f32; 3] = [120.0, 240.0, 240.0];
const TILT_LIMITS: [f32; 3] = [45.0, 90.0, 60.0];
const MAX_TILT: f32 = 20.0;
const CEILING: f32 = 6000.0;
const HULL_HALF_WIDTH: f32 = 72.0;
const SPAWN_STEP: f32 = 32.0;
const SPAWN_STEPS: usize = 48;
const BOARD_RADIUS: f32 = 190.0;
const EXIT_DISTANCE: f32 = 120.0;
const EXIT_DROP: f32 = 160.0;
const REMOVE_DROP: f32 = 16384.0;
const CAMERA_DISTANCE: f32 = 460.0;
const CAMERA_RISE: f32 = 70.0;
const CAMERA_PITCH: f32 = 80.0;
const SEAT_BELOW_CENTER: f32 = 40.0;
const PLAYER_MINS: [f32; 3] = [-15.0, -15.0, 0.0];
const PLAYER_MAXS: [f32; 3] = [15.0, 15.0, 70.0];
const MASK_PLAYER_SOLID: u32 = 0x0281_0011;
const USE: u32 = buttons::USE | buttons::USE_RELOAD;

const HELICOPTER_NAMES: [&str; 10] = [
    "littlebird",
    "blackhawk",
    "pavelow",
    "cobra",
    "apache",
    "mi17",
    "mi28",
    "hind",
    "ch46",
    "helicopter",
];
const PART_NAMES: [&str; 7] = [
    "destroy", "_dst", "piece", "wreck", "crash", "rotor", "blade",
];

#[derive(Clone, Copy, Debug)]
pub(crate) struct Airframe {
    ceiling: f32,
    grounded: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pilot {
    vehicle: u64,
    weapons_disabled: bool,
    usability_disabled: bool,
    viewmodel_hidden: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Stick {
    forward: f32,
    right: f32,
    climb: f32,
    boost: bool,
    yaw: Option<f32>,
}

fn squash(name: &str) -> String {
    name.to_ascii_lowercase().replace(['_', '-'], "")
}

fn helicopter_rank(name: &str) -> Option<usize> {
    let lower = name.to_ascii_lowercase();
    if !lower.starts_with("vehicle_") || PART_NAMES.iter().any(|part| lower.contains(part)) {
        return None;
    }
    let squashed = squash(name);
    HELICOPTER_NAMES
        .iter()
        .position(|kind| squashed.contains(kind))
}

pub(crate) fn helicopter_models<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut models: Vec<_> = names
        .filter_map(|name| Some((helicopter_rank(name)?, name.len(), name.to_owned())))
        .collect();
    models.sort();
    models.into_iter().map(|(_, _, name)| name).collect()
}

pub(crate) fn choose_model(models: &[String], requested: &str) -> Result<String, String> {
    let listed = || {
        if models.is_empty() {
            "this level loads no helicopter models".to_owned()
        } else {
            format!("this level loads: {}", models.join(", "))
        }
    };
    if requested.is_empty() {
        return models
            .iter()
            .find(|name| helicopter_rank(name) == Some(0))
            .cloned()
            .ok_or_else(|| format!("no Little Bird model here; {}", listed()));
    }
    models
        .iter()
        .find(|name| name.eq_ignore_ascii_case(requested))
        .cloned()
        .ok_or_else(|| format!("`{requested}` is not a flyable model; {}", listed()))
}

fn tell(world: &mut World, client: u32, text: &str) {
    let _ = crate::script::host::hud::print(world, Some(client), false, &[Value::string(text)]);
}

fn owner(world: &World, id: u64) -> Option<crate::AuthorityModelOwner> {
    world
        .round_script
        .entities
        .get(&id)?
        .presence
        .map(crate::AuthorityModelOwner::ScriptModel)
}

fn pose(world: &mut World, id: u64) -> (Vec3, [f32; 3]) {
    let runtime = &mut world.round_script;
    (
        Vec3::from_array(vec_field(runtime, id, "origin")),
        vec_field(runtime, id, "angles"),
    )
}

fn hull(world: &mut World, id: u64) -> Result<(Vec3, Vec3), String> {
    let (center, half) = physics::bounds(world, id)?;
    Ok((
        center,
        Vec3::new(
            half.x.min(HULL_HALF_WIDTH),
            half.y.min(HULL_HALF_WIDTH),
            half.z,
        ),
    ))
}

fn sweep(
    world: &World,
    start: Vec3,
    end: Vec3,
    mins: [f32; 3],
    maxs: [f32; 3],
    tracemask: u32,
    exclude: Option<crate::AuthorityModelOwner>,
) -> clipmap_iw4::trace::Trace {
    world.trace_world_box_except(
        movement_iw4::GroundTraceInput {
            start: start.to_array(),
            end: end.to_array(),
            mins,
            maxs,
            tracemask,
        },
        exclude,
    )
}

fn sweep_hull(
    world: &World,
    start: Vec3,
    end: Vec3,
    half: Vec3,
    exclude: Option<crate::AuthorityModelOwner>,
) -> clipmap_iw4::trace::Trace {
    sweep(
        world,
        start,
        end,
        (-half).to_array(),
        half.to_array(),
        crate::bullet_collision::MASK_PHYS_WORLD,
        exclude,
    )
}

fn alive(world: &World, client: u32) -> bool {
    world
        .client_meta(crate::ClientId(client))
        .is_some_and(|meta| meta.lifecycle == crate::ClientLifecycle::Alive)
}

fn pilot_of(world: &World, vehicle: u64) -> Option<u32> {
    world
        .round_script
        .players
        .iter()
        .find(|(_, slot)| slot.piloting.is_some_and(|pilot| pilot.vehicle == vehicle))
        .map(|(client, _)| *client)
}

pub(crate) fn toggle(world: &mut World, client: u32, requested: &str) -> bool {
    if let Some(pilot) = world
        .round_script
        .players
        .get(&client)
        .and_then(|slot| slot.piloting)
    {
        let ground = exit_spot(world, pilot.vehicle, REMOVE_DROP);
        release(world, client, ground);
        world.round_script.delete_entity(pilot.vehicle);
        return true;
    }
    match spawn(world, client, requested) {
        Ok(()) => true,
        Err(error) => {
            diag::warn!(Sim, "littlebird: client={client} {error}");
            tell(world, client, &format!("littlebird: {error}"));
            false
        }
    }
}

fn spawn(world: &mut World, client: u32, requested: &str) -> Result<(), String> {
    can_board(world, client)?;
    let model = world.flyable_model(requested)?;
    let kind = helicopter_rank(&model).map(|rank| HELICOPTER_NAMES[rank]);
    let definition = world
        .vehicle_definitions()
        .find(|name| kind.is_some_and(|kind| squash(name).contains(kind)))
        .map(str::to_owned);
    let ps = *world
        .player(crate::ClientId(client))
        .ok_or("player has not spawned")?;
    let angles = [0.0, ps.viewangles[1], 0.0];
    let vehicle = spawn_vehicle(
        world,
        "script_vehicle",
        ps.origin,
        angles,
        &model,
        Some(Heli {
            owner: Some(client),
            engine: definition
                .as_deref()
                .and_then(|name| world.vehicle_engine(name))
                .cloned()
                .map(engine::Engine::new),
            flight: Some(Airframe {
                ceiling: ps.origin[2] + CEILING,
                grounded: false,
            }),
            ..Heli::default()
        }),
    )?;
    let Value::Object(id) = vehicle else {
        return Err("helicopter allocation did not return an entity".into());
    };
    let placed = place(world, id, Vec3::from_array(ps.origin));
    if let Err(error) = placed {
        world.round_script.delete_entity(id);
        return Err(error);
    }
    let rotor = kind.and_then(|kind| world.rotor_clip(kind));
    let entity = world.round_script.entities.get_mut(&id).unwrap();
    entity.can_damage = false;
    entity.anim_op = rotor.map(|clip| Some(clip.as_str().into()));
    diag::info!(
        Sim,
        "littlebird: client={client} model={model} definition={definition:?} rotor={}",
        entity.anim_op.is_some()
    );
    board(world, client, id)
}

fn place(world: &mut World, id: u64, feet: Vec3) -> Result<(), String> {
    let (center, half) = hull(world, id)?;
    let angles = pose(world, id).1;
    let offset = rotated(center, angles);
    let exclude = owner(world, id);
    let at = (0..SPAWN_STEPS)
        .map(|step| feet + Vec3::Z * (half.z + 8.0 + step as f32 * SPAWN_STEP))
        .find(|at| sweep_hull(world, *at, *at, half, exclude).startsolid == 0)
        .ok_or("no room for a helicopter here; move into the open")?;
    world
        .round_script
        .set_object_field(id, "origin", Value::Vector((at - offset).to_array()));
    Ok(())
}

fn rotated(v: Vec3, angles: [f32; 3]) -> Vec3 {
    let axis = math_iw4::angles_to_axis([0.0, angles[1], 0.0]).map(Vec3::from_array);
    axis[0] * v.x + axis[1] * v.y + axis[2] * v.z
}

fn can_board(world: &World, client: u32) -> Result<(), String> {
    if !alive(world, client) {
        return Err("you must be alive".into());
    }
    let slot = world
        .round_script
        .players
        .get(&client)
        .ok_or("player has disconnected")?;
    let walking = world
        .player(crate::ClientId(client))
        .is_some_and(|ps| ps.pm_type == 0);
    if slot.link.is_some() || !walking {
        return Err("the mission or noclip is controlling you right now".into());
    }
    Ok(())
}

fn board(world: &mut World, client: u32, vehicle: u64) -> Result<(), String> {
    can_board(world, client)?;
    let (center, _) = physics::bounds(world, vehicle)?;
    let id = crate::ClientId(client);
    let controls = world
        .client_meta(id)
        .ok_or("player has disconnected")?
        .controls;
    let identity = math_iw4::angles_to_axis([0.0; 3]);
    players::link_player(
        world,
        client,
        PlayerLink {
            parent: vehicle,
            tag: None,
            origin: [center.x, center.y, center.z - SEAT_BELOW_CENTER],
            angles: [0.0; 3],
            use_offset: true,
            view: LinkView::Free,
            clamp: None,
            parent_axis: identity,
            view_fraction: 0.0,
            use_tag_angles: false,
            link_axis: identity,
            restore_view: None,
            blend: None,
            clamp_transition: None,
        },
    );
    if let Some(ps) = world.player_mut(id) {
        ps.link_flags |= playerstate_iw4::LINK_FLAGS_WEAPON_VIEW_ONLY;
    }
    let held = &mut world.client_meta_mut(id).controls;
    held.weapons_disabled = true;
    held.usability_disabled = true;
    held.viewmodel_hidden = true;
    let slot = world.round_script.players.get_mut(&client).unwrap();
    slot.pressed_buttons = 0;
    slot.piloting = Some(Pilot {
        vehicle,
        weapons_disabled: controls.weapons_disabled,
        usability_disabled: controls.usability_disabled,
        viewmodel_hidden: controls.viewmodel_hidden,
    });
    show_body(world, client, false);
    tell(
        world,
        client,
        "Move: fly   Look: turn   Jump: climb   Crouch: descend   Sprint: faster   Use: get out",
    );
    Ok(())
}

fn show_body(world: &mut World, client: u32, shown: bool) {
    let runtime = &mut world.round_script;
    let Some(object) = runtime.players.get(&client).map(|slot| slot.object) else {
        return;
    };
    let (Some(entity), Some(bit)) = (runtime.entities.get_mut(&object), 1u64.checked_shl(client))
    else {
        return;
    };
    if shown {
        entity.hidden_from &= !bit;
    } else {
        entity.hidden_from |= bit;
    }
}

fn release(world: &mut World, client: u32, spot: Option<Vec3>) {
    let Some(pilot) = world
        .round_script
        .players
        .get_mut(&client)
        .and_then(|slot| slot.piloting.take())
    else {
        return;
    };
    let id = crate::ClientId(client);
    players::unlink_player(world, client);
    if world.client_meta(id).is_some() {
        let controls = &mut world.client_meta_mut(id).controls;
        controls.weapons_disabled = pilot.weapons_disabled;
        controls.usability_disabled = pilot.usability_disabled;
        controls.viewmodel_hidden = pilot.viewmodel_hidden;
    }
    show_body(world, client, true);
    if let Some(spot) = spot {
        world.set_origin(id, spot.to_array());
    }
}

fn exit_spot(world: &mut World, vehicle: u64, drop: f32) -> Option<Vec3> {
    let (center, _) = physics::bounds(world, vehicle).ok()?;
    let (origin, angles) = pose(world, vehicle);
    let middle = origin + rotated(center, angles) - Vec3::Z * SEAT_BELOW_CENTER;
    let exclude = owner(world, vehicle);
    [90.0, -90.0, 180.0, 0.0].into_iter().find_map(|turn| {
        let forward = math_iw4::angle_vectors([0.0, angles[1] + turn, 0.0]).0;
        let side = middle + Vec3::from_array(forward) * EXIT_DISTANCE;
        let step = |start, end| {
            sweep(
                world,
                start,
                end,
                PLAYER_MINS,
                PLAYER_MAXS,
                MASK_PLAYER_SOLID,
                exclude,
            )
        };
        let out = step(middle, side);
        if out.startsolid != 0 || out.fraction < 1.0 {
            return None;
        }
        let down = side - Vec3::Z * drop;
        let floor = step(side, down);
        (floor.startsolid == 0 && floor.fraction < 1.0 && floor.normal[2] >= 0.7)
            .then(|| side + (down - side) * floor.fraction + Vec3::Z * 0.125)
    })
}

pub(super) fn seat_players(world: &mut World) {
    let rows: Vec<_> = world
        .round_script
        .players
        .iter_mut()
        .map(|(client, slot)| {
            let used = std::mem::take(&mut slot.pressed_buttons) & USE != 0;
            (*client, slot.piloting, used)
        })
        .collect();
    for (client, piloting, used) in rows {
        let Some(pilot) = piloting else {
            if used {
                board_nearby(world, client);
            }
            continue;
        };
        let linked = world
            .round_script
            .players
            .get(&client)
            .and_then(|slot| slot.link.as_ref())
            .is_some_and(|link| link.parent == pilot.vehicle);
        if !linked || !alive(world, client) || !world.round_script.live(&pilot.vehicle) {
            release(world, client, None);
        } else if used {
            match exit_spot(world, pilot.vehicle, EXIT_DROP) {
                Some(spot) => release(world, client, Some(spot)),
                None => tell(world, client, "Land in the open to get out"),
            }
        }
    }
}

fn board_nearby(world: &mut World, client: u32) {
    let usable = world
        .client_meta(crate::ClientId(client))
        .is_some_and(|meta| !meta.controls.usability_disabled && !meta.controls.frozen);
    let Some(at) = world
        .player(crate::ClientId(client))
        .filter(|_| usable)
        .map(|ps| Vec3::from_array(ps.origin))
    else {
        return;
    };
    let parked: Vec<u64> = world
        .round_script
        .vehicles
        .iter()
        .filter(|(id, heli)| heli.flight.is_some() && world.round_script.live(id))
        .map(|(id, _)| *id)
        .collect();
    let mut nearest: Option<(f32, u64)> = None;
    for id in parked {
        let distance = pose(world, id).0.distance(at);
        if distance <= BOARD_RADIUS
            && nearest.is_none_or(|(best, _)| distance < best)
            && pilot_of(world, id).is_none()
        {
            nearest = Some((distance, id));
        }
    }
    if let Some((_, vehicle)) = nearest {
        let _ = board(world, client, vehicle);
    }
}

fn stick(world: &World, vehicle: u64) -> Option<Stick> {
    let client = pilot_of(world, vehicle)?;
    let id = crate::ClientId(client);
    let yaw = world.player(id)?.viewangles[1];
    if world.client_meta(id)?.controls.frozen {
        return Some(Stick::default());
    }
    let slot = world.round_script.players.get(&client)?;
    let held = |mask: u32| slot.held_buttons & mask != 0;
    let axis = |value: i8| (f32::from(value) / 127.0).clamp(-1.0, 1.0);
    Some(Stick {
        forward: axis(slot.movement_input[0]),
        right: axis(slot.movement_input[1]),
        climb: f32::from(u8::from(held(buttons::JUMP)))
            - f32::from(u8::from(held(buttons::CROUCH | buttons::PRONE))),
        boost: held(buttons::SPRINT),
        yaw: Some(yaw),
    })
}

fn steer(velocity: Vec3, yaw: f32, stick: Option<Stick>) -> Vec3 {
    let (planar, climb) = match stick {
        Some(stick) => {
            let (forward, right, _) = math_iw4::angle_vectors([0.0, yaw, 0.0]);
            let speed = if stick.boost {
                BOOST_SPEED
            } else {
                CRUISE_SPEED
            };
            let wanted = (Vec3::from_array(forward) * stick.forward
                + Vec3::from_array(right) * stick.right)
                .clamp_length_max(1.0);
            (wanted * speed, stick.climb * CLIMB_SPEED)
        }
        None => (Vec3::ZERO, -UNPILOTED_SINK),
    };
    let level = velocity.with_z(0.0);
    let level = level + (planar - level).clamp_length_max(ACCEL * TICK_S);
    let step = CLIMB_ACCEL * TICK_S;
    level.with_z(velocity.z + (climb - velocity.z).clamp(-step, step))
}

fn tilt(velocity: Vec3, yaw: f32) -> [f32; 2] {
    let (forward, right, _) = math_iw4::angle_vectors([0.0, yaw, 0.0]);
    let lean = |axis: [f32; 3]| {
        (velocity.dot(Vec3::from_array(axis)) / CRUISE_SPEED).clamp(-1.0, 1.0) * MAX_TILT
    };
    [lean(forward), lean(right)]
}

pub(super) fn advance(world: &mut World, id: u64) -> Result<physics::Motion, String> {
    let (center, half) = hull(world, id)?;
    let (origin, mut angles) = pose(world, id);
    let exclude = owner(world, id);
    let stick = stick(world, id);
    let heli = &world.round_script.vehicles[&id];
    let mut frame = heli.flight.ok_or("vehicle has no flight model")?;
    let mut angular = heli.angle_vel;
    let mut velocity = Vec3::from_array(heli.velocity);

    let start = origin + rotated(center, angles);
    if let Some(yaw) = stick.and_then(|stick| stick.yaw) {
        update_angle(&mut angles[1], &mut angular[1], yaw, YAW_LIMITS, 0.0);
    } else {
        angular[1] = 0.0;
    }
    velocity = steer(velocity, angles[1], stick);
    if start.z >= frame.ceiling {
        velocity.z = velocity.z.min(0.0);
    }

    let mut at = start;
    let mut left = TICK_S;
    frame.grounded = false;
    for _ in 0..4 {
        if left <= f32::EPSILON {
            break;
        }
        let end = at + velocity * left;
        let trace = sweep_hull(world, at, end, half, exclude);
        if trace.startsolid != 0 {
            velocity = Vec3::ZERO;
            if stick.is_some_and(|stick| stick.climb > 0.0) {
                at.z += CLIMB_SPEED * left;
            }
            break;
        }
        at += (end - at) * trace.fraction;
        if trace.fraction >= 1.0 {
            break;
        }
        let normal = Vec3::from_array(trace.normal);
        velocity -= normal * velocity.dot(normal).min(0.0);
        at += normal * 0.125;
        if normal.z >= 0.7 {
            frame.grounded = true;
            velocity = velocity.with_z(velocity.z.max(0.0));
        }
        left *= 1.0 - trace.fraction;
    }

    let lean = if frame.grounded {
        [0.0; 2]
    } else {
        tilt(velocity, angles[1])
    };
    for (axis, target) in [(0, lean[0]), (2, lean[1])] {
        update_angle(
            &mut angles[axis],
            &mut angular[axis],
            target,
            TILT_LIMITS,
            0.0,
        );
    }
    let next = at - rotated(center, angles);
    if !next.is_finite() || !velocity.is_finite() || !angles.into_iter().all(f32::is_finite) {
        return Err("helicopter flight produced non-finite motion".into());
    }
    let heli = world.round_script.vehicles.get_mut(&id).unwrap();
    heli.flight = Some(frame);
    heli.angle_vel = angular;
    heli.speed = velocity.length();
    heli.heading = math_iw4::angle_vectors([0.0, angles[1], 0.0]).0;
    Ok(physics::Motion {
        origin: next.to_array(),
        angles,
        velocity: velocity.to_array(),
        notes: Vec::new(),
    })
}

pub(super) fn aim_camera(world: &mut World, id: u64) {
    let Some(client) = pilot_of(world, id) else {
        return;
    };
    let Ok((center, _)) = physics::bounds(world, id) else {
        return;
    };
    let (origin, angles) = pose(world, id);
    let focus = origin + rotated(center, angles) + Vec3::Z * CAMERA_RISE;
    let Some(view) = world
        .player(crate::ClientId(client))
        .map(|ps| ps.viewangles)
    else {
        return;
    };
    let angles = [
        math_iw4::angle_subtract(view[0], 0.0).clamp(-CAMERA_PITCH, CAMERA_PITCH),
        view[1],
        0.0,
    ];
    let back = focus - Vec3::from_array(math_iw4::angle_vectors(angles).0) * CAMERA_DISTANCE;
    let trace = sweep(
        world,
        focus,
        back,
        [-4.0; 3],
        [4.0; 3],
        MASK_PLAYER_SOLID,
        owner(world, id),
    );
    let camera = focus + (back - focus) * trace.fraction;
    // The renderer hides the entity a linked view names, so this names the pilot.
    world
        .client_meta_mut(crate::ClientId(client))
        .linked_weapon_view = Some(crate::LinkedWeaponView {
        entity_num: client as i32,
        origin: camera.to_array(),
        angles,
    });
}
