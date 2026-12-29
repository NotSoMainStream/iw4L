use super::*;

pub(super) struct Profile {
    cruise: [f32; 2],
    sprint: [f32; 2],
    slow: Option<[f32; 2]>,
    yaw: [f32; 3],
    tilt: [f32; 2],
    turning: f32,
    separate_climb: bool,
    hover: Option<HoverSpec>,
}

struct HoverSpec {
    radius: f32,
    speed: f32,
    accel: f32,
    tilt: [f32; 2],
}

pub(super) enum Steering {
    Aim,
    Door,
}

pub(super) const LITTLE_BIRD: Profile = Profile {
    cruise: [100.0 * MPH, 25.0 * MPH],
    sprint: [150.0 * MPH, 37.5 * MPH],
    slow: None,
    yaw: [180.0, 90.0, 22.5],
    tilt: [25.0, 50.0],
    turning: 0.9,
    separate_climb: true,
    hover: None,
};

pub(super) const APACHE: Profile = Profile {
    cruise: [60.0 * MPH, 25.0 * MPH],
    sprint: [100.0 * MPH, 45.0 * MPH],
    slow: None,
    yaw: [75.0, 45.0, 45.0],
    tilt: [30.0, 30.0],
    turning: 0.9,
    separate_climb: false,
    hover: None,
};

pub(super) const BLACK_HAWK: Profile = Profile {
    cruise: [75.0 * MPH, 18.75 * MPH],
    sprint: [100.0 * MPH, 25.0 * MPH],
    slow: None,
    yaw: [90.0, 25.0, 15.0],
    tilt: [25.0, 25.0],
    turning: 0.9,
    separate_climb: true,
    hover: Some(HoverSpec {
        radius: 32.0,
        speed: 10.0,
        accel: 3.0,
        tilt: [5.0, 10.0],
    }),
};

pub(super) const BLACK_HAWK_DOOR: Profile = Profile {
    cruise: [20.0 * MPH, 20.0 * MPH],
    sprint: [30.0 * MPH, 20.0 * MPH],
    slow: Some([10.0 * MPH, 20.0 * MPH]),
    yaw: [90.0, 25.0, 15.0],
    tilt: [20.0, 20.0],
    turning: 0.9,
    separate_climb: true,
    hover: Some(HoverSpec {
        radius: 50.0,
        speed: 10.0,
        accel: 3.0,
        tilt: [0.0, 0.0],
    }),
};

const DOOR_YAW: [f32; 2] = [65.0, YAW_LIMITS[1]];

pub(super) fn fly(
    world: &mut World,
    id: u64,
    stick: Stick,
    angles: &mut [f32; 3],
    angular: &mut [f32; 3],
    profile: &Profile,
    steering: Steering,
) -> (Vec3, feel::Push) {
    let (origin, _) = pose(world, id);
    let hover_allowed = if profile.hover.is_none() {
        false
    } else {
        let clear = world.round_script.vehicles[&id]
            .flight
            .is_some_and(|frame| !frame.crew.holds_still() && !frame.grounded);
        clear
            && hull(world, id).is_ok_and(|(center, half)| {
                let start = origin + rotated(center, *angles);
                let trace = sweep_hull(
                    world,
                    start,
                    start - Vec3::Z * HOVER_CLEARANCE,
                    half,
                    owner(world, id),
                );
                trace.startsolid == 0 && trace.fraction >= 1.0
            })
    };
    let velocity = Vec3::from_array(world.round_script.vehicles[&id].velocity);
    let mut door_rate = None;
    if matches!(steering, Steering::Door) {
        let old = angles[1];
        let wanted = stick.yaw_input * DOOR_YAW[0];
        let step = DOOR_YAW[1] * TICK_S;
        angular[1] += (wanted - angular[1]).clamp(-step, step);
        angles[1] = math_iw4::angle_subtract(old + angular[1] * TICK_S, 0.0);
        world
            .round_script
            .set_object_field(id, "angles", Value::Vector(*angles));
        door_rate = Some(angular[1]);
    }

    let heli = world.round_script.vehicles.get_mut(&id).unwrap();
    let [speed, accel] = match profile.slow {
        Some(slow) if stick.slow => slow,
        _ if stick.boost => profile.sprint,
        _ => profile.cruise,
    };
    let course = match steering {
        Steering::Door => angles[1],
        Steering::Aim if stick.yaw.is_some() => angles[1],
        Steering::Aim => stick.course,
    };
    let (forward, right, _) = math_iw4::angle_vectors([0.0, course, 0.0]);
    let input = if profile.separate_climb {
        (Vec3::from_array(forward) * stick.forward + Vec3::from_array(right) * stick.right)
            .clamp_length_max(1.0)
    } else {
        (Vec3::from_array(forward) * stick.forward
            + Vec3::from_array(right) * stick.right
            + Vec3::Z * stick.climb)
            .clamp_length_max(1.0)
    };
    let direction = input.normalize_or_zero();
    let planar = velocity.with_z(0.0);
    let planar_speed = planar.length();
    let speed_now = if profile.separate_climb {
        planar_speed
    } else {
        velocity.length()
    };
    heli.speed = speed_now;
    heli.heading = if speed_now > 0.0 {
        (if profile.separate_climb {
            planar
        } else {
            velocity
        })
        .normalize()
        .to_array()
    } else {
        direction.to_array()
    };
    heli.max_speed = speed * input.length();
    heli.accel = accel;
    heli.decel = accel;
    heli.turning = profile.turning;

    let idle = input == Vec3::ZERO
        && (!profile.separate_climb || (stick.climb == 0.0 && velocity.z.abs() < 0.5));
    let mut hovering = false;
    if let Some(hover) = &profile.hover {
        if hover_allowed && idle {
            if heli.hover.is_none() {
                heli.hover = Some(Hover {
                    radius: hover.radius,
                    speed: hover.speed,
                    accel: hover.accel,
                    center: None,
                    velocity: [0.0; 3],
                    phase: 0.0,
                });
            }
            if let Some(current) = &mut heli.hover {
                current.radius = hover.radius;
                current.speed = hover.speed;
                current.accel = hover.accel;
                hovering = current.center.is_some();
            }
            if hovering {
                heli.speed = 0.0;
            }
        } else {
            heli.hover = None;
        }
    }
    let tilt = if hovering {
        profile.hover.as_ref().unwrap().tilt
    } else {
        profile.tilt
    };
    heli.max_pitch = tilt[0];
    heli.max_roll = tilt[1];

    match steering {
        Steering::Door => {
            heli.yaw_speed = 0.0;
            heli.yaw_accel = 0.0;
            heli.yaw_decel = 0.0;
            heli.angle_vel[1] = 0.0;
            heli.target_yaw = Some(angles[1]);
        }
        Steering::Aim => {
            [heli.yaw_speed, heli.yaw_accel, heli.yaw_decel] = profile.yaw;
            heli.target_yaw = Some(stick.yaw.unwrap_or(angles[1]));
            if stick.yaw.is_none() {
                heli.angle_vel[1] = 0.0;
            }
        }
    }
    heli.goal = (input != Vec3::ZERO).then(|| (origin + direction * speed).to_array());
    heli.stop_at_goal = heli.goal.is_none();

    let motion = kinematic_motion(world, id);
    let heli = world.round_script.vehicles.get_mut(&id).unwrap();
    heli.goal = None;
    heli.target_yaw = None;
    if let Some(rate) = door_rate {
        heli.angle_vel[1] = rate;
    }
    *angles = motion.angles;
    *angular = heli.angle_vel;
    let next_flat = Vec3::from_array(motion.velocity);
    let next = if profile.separate_climb {
        let rise = if hovering {
            0.0
        } else {
            let wanted = stick.climb * CLIMB_SPEED;
            let step = CLIMB_ACCEL * TICK_S;
            velocity.z + (wanted - velocity.z).clamp(-step, step)
        };
        next_flat.with_z(rise)
    } else {
        next_flat
    };
    let push = if profile.separate_climb {
        feel::Push {
            hold: input,
            pull: ((next_flat - velocity.with_z(0.0)) / (accel * TICK_S)).clamp_length_max(1.0),
            pace: (next_flat.length() / speed).min(1.0),
        }
    } else {
        feel::Push {
            hold: input,
            pull: ((next - velocity).with_z(0.0) / (accel * TICK_S)).clamp_length_max(1.0),
            pace: (next.length() / speed).min(1.0),
        }
    };
    (next, push)
}

pub(super) fn aim(
    heli: &Heli,
    velocity: Vec3,
    aimed: f32,
    angles: &mut [f32; 3],
    angular: &mut [f32; 3],
) {
    let before = Vec3::from_array(heli.velocity).length();
    let pitch = body_tilt(heli, velocity.to_array(), angles[1], before, 0.0)[0];
    let ratio = if heli.def_accel > 0.0 {
        (heli.accel / heli.def_accel).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let rate = 1.0 + 44.0 * ratio;
    update_angle(
        &mut angles[0],
        &mut angular[0],
        (pitch + aimed).min(MAX_AIM_TILT),
        [45.0, rate, rate * 0.4],
        0.0,
    );
}
