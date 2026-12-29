use super::*;
use crate::script::host::presence;
use glam::{Vec2, Vec3, Vec3Swizzles};
use std::{collections::HashMap, sync::Arc};

const FOUR_WHEELS: u32 = 0;
const TANK: u32 = 1;
const FACING_NODE: &str = "info_vehicle_node_rotate";
const STEP_UP: f32 = 64.0;
const STEP_DOWN: f32 = 256.0;
const SETTLE: f32 = 0.35;
const TURN_RADIUS: f32 = 150.0;
const LOOKAHEAD_S: f32 = 1.0;
const MIN_REACH: f32 = 128.0;
const STOPPED: f32 = 0.1;
const ROUTE_LENGTH: f32 = 2048.0;
const ROUTE_NODES: usize = 16;
const PACE_NODES: usize = 64;
const WHEEL_SPREAD: f32 = 0.6;
const DEFAULT_HALF: Vec3 = Vec3::new(90.0, 45.0, 40.0);

#[derive(Clone, Copy, Debug)]
struct Pace {
    speed: f32,
    left: f32,
}

#[derive(Clone, Debug)]
pub(super) struct Road {
    leg: Vec2,
    left: f32,
    grade: f32,
    height: f32,
    route: Vec<Vec2>,
    ends: bool,
    lookahead: f32,
    facing: Option<f32>,
    pace: Option<Pace>,
    wheels: Option<[Vec3; 4]>,
}

type Links = HashMap<Arc<str>, Option<u64>>;

impl Road {
    fn remaining(&self, goal: Vec2) -> f32 {
        let spans = std::iter::once(&goal)
            .chain(&self.route)
            .zip(&self.route)
            .map(|(from, to)| from.distance(*to));
        self.left + spans.sum::<f32>()
    }

    fn aim(&self, goal: Vec2, reach: f32) -> Vec2 {
        let mut rest = reach - self.left;
        if rest <= 0.0 {
            return goal + self.leg * rest;
        }
        let mut from = goal;
        for &to in &self.route {
            let span = from.distance(to);
            if rest < span {
                return from.lerp(to, rest / span);
            }
            rest -= span;
            from = to;
        }
        from
    }
}

pub(super) fn drives(vehicle: &Heli) -> bool {
    vehicle.road.is_some() && !vehicle.physics.is_some_and(|body| body.wrecked)
}

pub(super) fn attach(runtime: &mut RoundScript, id: u64) {
    let campaign = runtime.profile == asset_core::RuntimeProfile::Campaign;
    let Some(vehicle) = runtime.vehicles.get_mut(&id) else {
        return;
    };
    let rolls = vehicle.flight.is_none()
        && vehicle
            .motion
            .is_some_and(|motion| matches!(motion.kind, FOUR_WHEELS | TANK));
    vehicle.road = (campaign && rolls).then(|| Road {
        leg: Vec2::ZERO,
        left: 0.0,
        grade: 0.0,
        height: 0.0,
        route: Vec::new(),
        ends: false,
        lookahead: LOOKAHEAD_S,
        facing: None,
        pace: None,
        wheels: vehicle.road.as_ref().and_then(|road| road.wheels),
    });
}

fn links(runtime: &mut RoundScript) -> Links {
    let nodes: Vec<u64> = runtime
        .entities
        .iter()
        .filter(|(_, entity)| entity.classname.starts_with("info_vehicle_node"))
        .map(|(id, _)| *id)
        .collect();
    let mut links = Links::new();
    for node in nodes {
        if let Value::String(name) = runtime.object_field(node, "targetname") {
            links
                .entry((&*name).into())
                .and_modify(|link| *link = None)
                .or_insert(Some(node));
        }
    }
    links
}

fn successor(
    runtime: &mut RoundScript,
    links: &Links,
    switch: Option<(u64, u64)>,
    from: u64,
) -> Option<(u64, Vec2)> {
    let next = match switch {
        Some((node, to)) if node == from => to,
        _ => match runtime.object_field(from, "target") {
            Value::String(name) => (*links.get(&*name)?)?,
            _ => return None,
        },
    };
    let origin = node(runtime, next).ok()?;
    Some((next, Vec3::from_array(origin).xy()))
}

pub(super) fn follow(runtime: &mut RoundScript, id: u64, reached: Option<u64>) {
    let Some(vehicle) = runtime.vehicles.get(&id) else {
        return;
    };
    let switch = vehicle.path_switch;
    let paces = vehicle
        .road
        .as_ref()
        .is_some_and(|road| road.pace.is_some());
    let (Some(target), Some(goal), true) = (
        vehicle.path_node,
        vehicle.goal.map(Vec3::from_array),
        vehicle.road.is_some(),
    ) else {
        return;
    };
    let origin = Vec3::from_array(vec_field(runtime, id, "origin"));
    let from = reached
        .and_then(|reached| node(runtime, reached).ok())
        .map_or(origin, Vec3::from_array);
    let height = goal.z;
    let grade = (goal.z - from.z) / from.xy().distance(goal.xy()).max(1.0);
    let (at, start, goal) = (origin.xy(), from.xy(), goal.xy());
    let links = links(runtime);
    let leg = (goal - start).normalize_or_zero();
    let mut route = Vec::new();
    let mut ends = false;
    let (mut tail, mut end, mut length) = (target, goal, 0.0);
    while length < ROUTE_LENGTH && route.len() < ROUTE_NODES {
        let Some((next, origin)) = successor(runtime, &links, switch, tail) else {
            ends = true;
            break;
        };
        length += end.distance(origin);
        (tail, end) = (next, origin);
        route.push(origin);
    }
    let lookahead = reached
        .and_then(|reached| node_value(runtime, reached, "lookahead").ok().flatten())
        .filter(|seconds| *seconds > 0.0);
    let turned = runtime
        .entities
        .get(&target)
        .is_some_and(|node| &*node.classname == FACING_NODE);
    let facing = turned.then(|| vec_field(runtime, target, "angles")[1]);
    let paced =
        reached.filter(|reached| matches!(node_value(runtime, *reached, "speed"), Ok(Some(_))));
    let pace = if reached.is_none() && paces {
        Some(pace_from(
            runtime,
            &links,
            switch,
            target,
            goal,
            at.distance(goal),
        ))
    } else {
        paced.map(|reached| next_pace(runtime, &links, switch, reached, start))
    };
    let road = runtime
        .vehicles
        .get_mut(&id)
        .and_then(|vehicle| vehicle.road.as_mut())
        .unwrap();
    road.leg = leg;
    road.grade = grade;
    road.height = height;
    road.left = (goal - at).dot(leg);
    road.route = route;
    road.ends = ends;
    road.lookahead = lookahead.unwrap_or(road.lookahead);
    road.facing = facing;
    road.pace = pace.unwrap_or(road.pace);
}

fn pace_from(
    runtime: &mut RoundScript,
    links: &Links,
    switch: Option<(u64, u64)>,
    target: u64,
    goal: Vec2,
    left: f32,
) -> Option<Pace> {
    if let Some(speed) = node_value(runtime, target, "speed").ok()? {
        let speed = (speed * MPH).max(MPH);
        return Some(Pace { speed, left });
    }
    let mut pace = next_pace(runtime, links, switch, target, goal)?;
    pace.left += left;
    Some(pace)
}

fn next_pace(
    runtime: &mut RoundScript,
    links: &Links,
    switch: Option<(u64, u64)>,
    mut from: u64,
    mut at: Vec2,
) -> Option<Pace> {
    let mut left = 0.0;
    for _ in 0..PACE_NODES {
        let (next, origin) = successor(runtime, links, switch, from)?;
        left += at.distance(origin);
        if let Some(speed) = node_value(runtime, next, "speed").ok()? {
            return Some(Pace {
                speed: (speed * MPH).max(MPH),
                left,
            });
        }
        (from, at) = (next, origin);
    }
    None
}

fn wheel_offsets(world: &mut World, id: u64) -> [Vec3; 4] {
    let tags: [Option<Vec3>; 4] = std::array::from_fn(|wheel| {
        let tag = format!("tag_wheel_{}", wheels::NAMES[wheel]);
        presence::tag_lookup(world, id, &tag)
            .flatten()
            .map(Vec3::from_array)
    });
    if let [
        Some(front_left),
        Some(front_right),
        Some(back_left),
        Some(back_right),
    ] = tags
        && front_left.x - back_left.x > 1.0
        && front_left.y - front_right.y > 1.0
    {
        return [front_left, front_right, back_left, back_right];
    }
    let (mid, half) = physics::bounds(world, id).unwrap_or((Vec3::ZERO, DEFAULT_HALF));
    let spread = half * WHEEL_SPREAD;
    [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)]
        .map(|(x, y)| Vec3::new(mid.x + x * spread.x, mid.y + y * spread.y, 0.0))
}

fn stand(
    world: &World,
    exclude: Option<crate::AuthorityModelOwner>,
    wheels: &[Vec3; 4],
    at: Vec3,
    yaw: f32,
    slope: Vec2,
) -> Option<(f32, Vec2)> {
    let axis = math_iw4::angles_to_axis([0.0, yaw, 0.0]).map(Vec3::from_array);
    let levels = wheels.map(|wheel| at.z + wheel.xy().dot(slope));
    let rises: [Option<f32>; 4] = std::array::from_fn(|index| {
        let (wheel, level) = (wheels[index], levels[index]);
        let spot = (at + axis[0] * wheel.x + axis[1] * wheel.y).with_z(level);
        let trace = world.trace_world_except(
            (spot + Vec3::Z * STEP_UP).to_array(),
            (spot - Vec3::Z * STEP_DOWN).to_array(),
            wheels::MASK_WHEEL_STATIC,
            exclude,
        );
        if trace.startsolid != 0 {
            Some(0.0)
        } else {
            (trace.fraction < 1.0).then_some(STEP_UP - (STEP_UP + STEP_DOWN) * trace.fraction)
        }
    });
    let touching = rises.iter().flatten().count();
    if touching == 0 {
        return None;
    }
    let rise = rises.iter().flatten().sum::<f32>() / touching as f32;
    let [front_left, front_right, back_left, back_right] =
        std::array::from_fn(|index| levels[index] + rises[index].unwrap_or(rise));
    let middle = (wheels[0] + wheels[1] + wheels[2] + wheels[3]).xy() * 0.25;
    let base = (wheels[0] + wheels[1] - wheels[2] - wheels[3]).x;
    let track = (wheels[0] - wheels[1] + wheels[2] - wheels[3]).y;
    let slope = Vec2::new(
        (front_left + front_right - back_left - back_right) / base,
        (front_left - front_right + back_left - back_right) / track,
    );
    let height = (front_left + front_right + back_left + back_right) * 0.25;
    Some((height - middle.dot(slope), slope))
}

pub(super) fn advance(world: &mut World, id: u64) -> physics::Motion {
    let known = world.round_script.vehicles[&id]
        .road
        .as_ref()
        .and_then(|road| road.wheels);
    let wheels = known.unwrap_or_else(|| wheel_offsets(world, id));
    let runtime = &mut world.round_script;
    let exclude = runtime.entities[&id]
        .presence
        .map(crate::AuthorityModelOwner::ScriptModel);
    let origin = Vec3::from_array(vec_field(runtime, id, "origin"));
    let angles = vec_field(runtime, id, "angles");
    let heli = runtime.vehicles.get_mut(&id).unwrap();
    let road = heli.road.as_mut().unwrap();
    let goal = heli
        .goal
        .filter(|_| heli.path_running && !heli.arrived)
        .map(|goal| Vec3::from_array(goal).xy());
    let (wanted, brake) = match goal {
        Some(goal) if road.ends => {
            let left = road.remaining(goal).max(0.0);
            (
                heli.max_speed.min((2.0 * heli.decel * left).sqrt()),
                heli.decel
                    .max(heli.speed * heli.speed / (2.0 * left.max(1.0))),
            )
        }
        Some(_) => (heli.max_speed, heli.decel),
        None => (0.0, heli.decel),
    };
    heli.speed = if wanted > heli.speed {
        (heli.speed + heli.accel * TICK_S).min(wanted)
    } else {
        (heli.speed - brake * TICK_S).max(wanted)
    };
    let travel = heli.speed * TICK_S;
    let mut step = travel;
    let ahead = Vec3::from_array(math_iw4::angle_vectors([0.0, angles[1], 0.0]).0).xy();
    let mut direction = ahead;
    let mut notes = Vec::new();
    let mut at = origin.xy();
    if let Some(goal) = goal {
        let reach = (heli.speed * road.lookahead).max(MIN_REACH);
        let to = road.aim(goal, reach) - at;
        step = step.min(to.length());
        direction = to.try_normalize().unwrap_or(direction);
        at += direction * step;
        road.left = if road.route.is_empty() {
            at.distance(goal)
        } else {
            (goal - at).dot(road.leg).min(road.left - travel)
        };
        let stop = road.route.is_empty();
        if road.left <= if stop { STOPPED } else { 0.0 } {
            heli.arrived = true;
            if stop {
                heli.speed = 0.0;
            }
            notes.push(("goal", Vec::new()));
        }
    } else {
        at += direction * step;
    }
    if let Some(pace) = &mut road.pace
        && step > 0.0
    {
        let share = step / pace.left.max(step);
        let speed = heli.path_speed + (pace.speed - heli.path_speed) * share;
        pace.left -= step;
        if !heli.manual_speed {
            heli.max_speed = speed;
        }
        heli.path_speed = speed;
    }
    road.wheels = Some(wheels);
    let facing = road.facing;
    let path = (
        road.height - road.grade * road.left.max(0.0),
        Vec2::new(road.grade * direction.dot(ahead), 0.0),
    );
    heli.angle_vel = [0.0; 3];
    heli.heading = direction.extend(0.0).to_array();
    if step <= 0.0 && known.is_some() {
        return physics::Motion {
            origin: origin.to_array(),
            angles,
            velocity: [0.0; 3],
            notes,
        };
    }
    let yaw = approach_angle(
        angles[1],
        facing.unwrap_or_else(|| math_iw4::vect_to_angles(heli.heading)[1]),
        (step / TURN_RADIUS).to_degrees(),
    );
    let slope = Vec2::new(-angles[0].to_radians().tan(), angles[2].to_radians().tan());
    let guess = at.extend(origin.z + slope.x * step * direction.dot(ahead));
    let (height, ground) = stand(world, exclude, &wheels, guess, yaw, slope).unwrap_or(path);
    let settle = if known.is_some() { SETTLE } else { 1.0 };
    let slope = slope.lerp(ground, settle);
    let next = at.extend(guess.z + (height - guess.z) * settle);
    physics::Motion {
        origin: next.to_array(),
        angles: [
            -slope.x.atan().to_degrees(),
            math_iw4::angle_subtract(yaw, 0.0),
            slope.y.atan().to_degrees(),
        ],
        velocity: ((next - origin) / TICK_S).to_array(),
        notes,
    }
}
