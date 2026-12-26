use super::*;
use std::sync::{Mutex, PoisonError};

pub const USAGE: &str = "helifeel [on | off | reset | <setting> <value>] — show or change how the Little Bird leans and swings (needs cheats)";

const NOSE_HOLD_SHARE: f32 = 0.65;
const BANK_HOLD_SHARE: f32 = 0.95;
const LEAN_PACE: f32 = 0.65;
const LEAN_SETTLE: f32 = 1.2;
const BANK_SPEED: f32 = 28.0;
const SWING_THROUGH: f32 = 25.0;
const LOOSE_LAG: f32 = 12.0;
const TIGHTEN: f32 = 1.5;
const TRAIL_PACE: f32 = 3.0;
const BOB: f32 = 5.0;
const SHAKE_EVERY_MS: i64 = 100;
const SHAKE_SECONDS: f32 = 0.2;
const SHAKE_RADIUS: f32 = 400.0;

#[derive(Clone, Copy, Debug)]
pub(super) struct Feel {
    on: bool,
    follow: f32,
    settle: f32,
    lean: f32,
    nose: f32,
    bank: f32,
    sway: f32,
    shake: f32,
    trail: f32,
    tilt: f32,
}

const DEFAULT: Feel = Feel {
    on: true,
    follow: 3.0,
    settle: 0.6,
    lean: 34.0,
    nose: 18.0,
    bank: 0.12,
    sway: 1.0,
    shake: 0.12,
    trail: 60.0,
    tilt: 0.3,
};

static FEEL: Mutex<Feel> = Mutex::new(DEFAULT);

type Setting = (&'static str, f32, f32, fn(&mut Feel) -> &mut f32);

const SETTINGS: [Setting; 9] = [
    ("follow", 1.0, 10.0, |feel| &mut feel.follow),
    ("settle", 0.2, 1.5, |feel| &mut feel.settle),
    ("lean", 0.0, 60.0, |feel| &mut feel.lean),
    ("nose", 0.0, 45.0, |feel| &mut feel.nose),
    ("bank", 0.0, 0.5, |feel| &mut feel.bank),
    ("sway", 0.0, 5.0, |feel| &mut feel.sway),
    ("shake", 0.0, 1.0, |feel| &mut feel.shake),
    ("trail", 0.0, 200.0, |feel| &mut feel.trail),
    ("tilt", 0.0, 1.0, |feel| &mut feel.tilt),
];

pub fn order(args: &[String]) -> Result<String, String> {
    let mut feel = FEEL.lock().unwrap_or_else(PoisonError::into_inner);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        [] => {}
        ["on"] => feel.on = true,
        ["off"] => feel.on = false,
        ["reset"] => *feel = DEFAULT,
        [name, value] => {
            let (name, low, high, field) = SETTINGS
                .into_iter()
                .find(|(known, ..)| known.eq_ignore_ascii_case(name))
                .ok_or(USAGE)?;
            *field(&mut feel) = value
                .parse()
                .ok()
                .filter(|value| (low..=high).contains(value))
                .ok_or_else(|| format!("{name} goes from {low} to {high}"))?;
        }
        _ => return Err(USAGE.into()),
    }
    let mut shown = *feel;
    let values = SETTINGS.map(|(name, .., field)| format!("{name} {}", field(&mut shown)));
    let state = if shown.on { "on" } else { "off" };
    Ok(format!("{state}   {}", values.join("   ")))
}

pub(super) fn of(frame: &Airframe) -> Option<Feel> {
    if !frame.loose {
        return None;
    }
    let feel = *FEEL.lock().unwrap_or_else(PoisonError::into_inner);
    feel.on.then_some(feel)
}

#[derive(Clone, Copy)]
pub(super) struct Push {
    pub(super) hold: Vec3,
    pub(super) pull: Vec3,
    pub(super) pace: f32,
}

impl Feel {
    pub(super) fn lean(&self, push: Push, angles: [f32; 3], yaw_speed: f32) -> [f32; 2] {
        let (forward, right, _) = math_iw4::angle_vectors([0.0, angles[1], 0.0]);
        let along =
            |axis: [f32; 3], held: f32| Vec3::from_array(axis).dot(push.pull.lerp(push.hold, held));
        [
            self.nose * along(forward, NOSE_HOLD_SHARE),
            self.lean * along(right, BANK_HOLD_SHARE) - self.bank * yaw_speed * push.pace,
        ]
    }

    pub(super) fn sway(&self, seconds: f32, pace: f32) -> [f32; 3] {
        let size = self.sway * (1.0 - 0.6 * pace);
        [
            0.6 * size * (seconds * 0.83 + 1.3).sin(),
            0.5 * size * (seconds * 0.61 + 0.4).sin(),
            size * (0.7 * (seconds * 1.05).sin() + 0.3 * (seconds * 1.9 + 2.0).sin()),
        ]
    }

    pub(super) fn bob(&self, seconds: f32) -> Vec3 {
        Vec3::Z * self.sway * BOB * (seconds * 1.1).cos()
    }

    pub(super) fn swing_yaw(&self, angle: &mut f32, speed: &mut f32, target: f32) {
        swing(
            angle,
            speed,
            target,
            self.follow,
            self.settle,
            YAW_LIMITS[0],
        );
    }

    pub(super) fn swing_nose(&self, angle: &mut f32, speed: &mut f32, target: f32) {
        self.swing_lean(angle, speed, target, PITCH_LIMITS[0]);
    }

    pub(super) fn swing_roll(&self, angle: &mut f32, speed: &mut f32, target: f32) {
        self.swing_lean(angle, speed, target, BANK_SPEED);
    }

    fn swing_lean(&self, angle: &mut f32, speed: &mut f32, target: f32, max: f32) {
        let pace = self.follow * LEAN_PACE;
        let settle = self.settle * LEAN_SETTLE;
        swing(angle, speed, target, pace, settle, max);
    }

    pub(super) fn trail(&self, trail: Vec3, pull: Vec3) -> Vec3 {
        trail + (pull * -self.trail - trail) * (TRAIL_PACE * TICK_S)
    }

    pub(super) fn chase_roll(&self, roll: f32) -> f32 {
        roll * self.tilt
    }

    pub(super) fn shake(&self, world: &mut World, client: Option<crate::ClientId>) {
        let eye = client
            .and_then(|client| world.client_meta(client))
            .and_then(|meta| meta.linked_weapon_view)
            .map(|view| view.origin);
        let Some(eye) = eye.filter(|_| self.shake > 0.0) else {
            return;
        };
        if players::now_ms(world) % SHAKE_EVERY_MS != 0 {
            return;
        }
        let shake = [
            Value::Float(self.shake),
            Value::Float(SHAKE_SECONDS),
            Value::Vector(eye),
            Value::Float(SHAKE_RADIUS),
        ];
        let _ = natives::scene_effects::earthquake(world, &Value::Undefined, &shake);
    }
}

fn swing(angle: &mut f32, speed: &mut f32, target: f32, follow: f32, settle: f32, max: f32) {
    let left = math_iw4::angle_subtract(target, *angle);
    let left = left + (left.abs() - LOOSE_LAG).max(0.0).copysign(left) * TIGHTEN;
    *speed += (follow * follow * left - 2.0 * settle * follow * *speed) * TICK_S;
    let limit = (SWING_THROUGH + follow * left.abs()).min(max);
    *speed = speed.clamp(-limit, limit);
    *angle = math_iw4::angle_subtract(*angle + *speed * TICK_S, 0.0);
}
