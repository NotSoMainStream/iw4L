use super::*;

const CRUISE: [f32; 2] = [60.0 * MPH, 25.0 * MPH];
const SPRINT: [f32; 2] = [100.0 * MPH, 45.0 * MPH];
const YAW: [f32; 3] = [75.0, 45.0, 45.0];
const TILT: f32 = 30.0;
const TURNING: f32 = 0.9;

pub(super) fn fly(
    world: &mut World,
    id: u64,
    stick: Stick,
    origin: Vec3,
    angles: &mut [f32; 3],
    angular: &mut [f32; 3],
) -> (Vec3, feel::Push) {
    let heli = world.round_script.vehicles.get_mut(&id).unwrap();
    let velocity = Vec3::from_array(heli.velocity);
    let [speed, accel] = if stick.boost { SPRINT } else { CRUISE };
    let course = if stick.yaw.is_some() {
        angles[1]
    } else {
        stick.course
    };
    let (forward, right, _) = math_iw4::angle_vectors([0.0, course, 0.0]);
    let input = (Vec3::from_array(forward) * stick.forward
        + Vec3::from_array(right) * stick.right
        + Vec3::Z * stick.climb)
        .clamp_length_max(1.0);
    let direction = input.normalize_or_zero();
    heli.speed = velocity.length();
    heli.heading = if heli.speed > 0.0 {
        velocity.normalize().to_array()
    } else {
        direction.to_array()
    };
    heli.max_speed = speed * input.length();
    heli.accel = accel;
    heli.decel = accel;
    heli.turning = TURNING;
    heli.max_pitch = TILT;
    heli.max_roll = TILT;
    [heli.yaw_speed, heli.yaw_accel, heli.yaw_decel] = YAW;
    heli.target_yaw = Some(stick.yaw.unwrap_or(angles[1]));
    if stick.yaw.is_none() {
        heli.angle_vel[1] = 0.0;
    }
    heli.goal = (input != Vec3::ZERO).then(|| (origin + direction * speed).to_array());
    heli.stop_at_goal = heli.goal.is_none();
    let motion = kinematic_motion(world, id);
    let heli = world.round_script.vehicles.get_mut(&id).unwrap();
    heli.goal = None;
    heli.target_yaw = None;
    *angles = motion.angles;
    *angular = heli.angle_vel;
    let next = Vec3::from_array(motion.velocity);
    let push = feel::Push {
        hold: input,
        pull: ((next - velocity).with_z(0.0) / (accel * TICK_S)).clamp_length_max(1.0),
        pace: (next.length() / speed).min(1.0),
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
    let rate = 1.0 + 44.0 * (heli.accel / heli.def_accel).clamp(0.0, 1.0);
    update_angle(
        &mut angles[0],
        &mut angular[0],
        (pitch + aimed).min(MAX_AIM_TILT),
        [45.0, rate, rate * 0.4],
        0.0,
    );
}
