use super::*;
use crate::script::host::natives;

const WEAPON: &str = "cobra_player_minigun_mp";
const EYE_TAG: &str = "tag_player";
const MUZZLE_TAG: &str = "tag_flash";
const WHITE_HOT: &str = "thermal_mp";
const BLACK_HOT: &str = "missilecam";
const VISION_MS: i32 = 500;
const THERMAL_FLAGS: u32 = 0x8 | 0x10;
const REMOTE: &str = "heli_remote_mp";
const SPREAD_DEGREES: f32 = 0.5;
const SHAKE: f32 = 0.2;
const SHAKE_SECONDS: f32 = 0.5;
const SHAKE_RADIUS: f32 = 1000.0;
const DOOR_WEAPON: &str = "weapon_blackhawk_minigun";
const DOOR_EYE_HEIGHT: f32 = 60.0;
const DOOR_SHOT_MS: i32 = 100;
const DOOR_SHAKE: f32 = 0.25;
const DOOR_SHAKE_SECONDS: f32 = 0.13;
const DOOR_SHAKE_RADIUS: f32 = 200.0;
const DOOR_SHELLS: &str = "shellejects/20mm_mp";
const BLAST_RADIUS: f32 = 128.0;
const BLAST_DAMAGE: [i32; 2] = [375, 225];
const TURRET_TAG: &str = "tag_turret";
const MOMENTUM_STEP: f32 = 0.02;
const FULL_SPIN: f32 = 60.0;
pub(super) const FIRE_LOOP: &str = "minigun_heli_gatling_fire";
const SPIN_UP: [(&str, i32); 4] = [
    ("minigun_heli_gatling_spinup1", 600),
    ("minigun_heli_gatling_spinup2", 500),
    ("minigun_heli_gatling_spinup3", 500),
    ("minigun_heli_gatling_spinup4", 500),
];
const SPIN_STEADY: (&str, i32) = ("minigun_heli_gatling_spin", 2500);
const SPIN_DOWN: [(&str, i32); 4] = [
    ("minigun_heli_gatling_spindown4", 500),
    ("minigun_heli_gatling_spindown3", 500),
    ("minigun_heli_gatling_spindown2", 500),
    ("minigun_heli_gatling_spindown1", 650),
];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Whine {
    #[default]
    Quiet,
    Up(usize),
    Steady,
    Down(usize),
}

impl Whine {
    fn started(momentum: f32) -> Self {
        let stage = (momentum * 4.0) as usize;
        if stage < SPIN_UP.len() {
            Self::Up(stage)
        } else {
            Self::Steady
        }
    }

    fn released(momentum: f32) -> Self {
        Self::Down((((1.0 - momentum) * 4.0) as usize).min(SPIN_DOWN.len() - 1))
    }

    fn next(self) -> Self {
        match self {
            Self::Up(stage) if stage + 1 < SPIN_UP.len() => Self::Up(stage + 1),
            Self::Up(_) | Self::Steady => Self::Steady,
            Self::Down(stage) if stage + 1 < SPIN_DOWN.len() => Self::Down(stage + 1),
            Self::Down(_) | Self::Quiet => Self::Quiet,
        }
    }

    fn sound(self) -> Option<(&'static str, i32)> {
        match self {
            Self::Quiet => None,
            Self::Up(stage) => Some(SPIN_UP[stage]),
            Self::Steady => Some(SPIN_STEADY),
            Self::Down(stage) => Some(SPIN_DOWN[stage]),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct MountedGun {
    weapon: u32,
    pub(super) eye: Vec3,
    pub(super) door: bool,
    pub(super) carrier_yaw: f32,
    muzzle: [f32; 3],
    spin: f32,
    momentum: f32,
    whine: Whine,
    next_whine_ms: i32,
    aim: [f32; 2],
    next_shot_ms: i32,
}

pub(crate) fn muzzle_of(runtime: &RoundScript, vehicle: u64) -> Option<[f32; 3]> {
    let gun = runtime.vehicles.get(&vehicle)?.flight?.turret?;
    gun.door.then_some(gun.muzzle)
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Scope {
    black_hot: bool,
    flags: u32,
    vision: Option<crate::VisionChange>,
}

pub(super) fn mount(
    world: &mut World,
    id: u64,
    local: impl Fn([f32; 3]) -> Vec3,
    door: bool,
) -> Option<MountedGun> {
    let weapon =
        crate::script_player::weapon_named(world, if door { DOOR_WEAPON } else { WEAPON }).ok()?;
    world.combat_facts_for(weapon)?;
    let (muzzle, _) = presence::tag_world(world, id, MUZZLE_TAG)?;
    let (eye, _) = presence::tag_world(world, id, EYE_TAG)?;
    let standing = if door { DOOR_EYE_HEIGHT } else { 0.0 };
    Some(MountedGun {
        weapon,
        door,
        carrier_yaw: pose(world, id).1[1],
        muzzle,
        spin: 0.0,
        momentum: 0.0,
        whine: Whine::Quiet,
        next_whine_ms: 0,
        eye: local(eye) + Vec3::Z * standing,
        aim: [0.0; 2],
        next_shot_ms: 0,
    })
}

pub(crate) fn turned_parts(heli: &Heli) -> Option<Vec<xmodel_runtime::TagRotation>> {
    let gun = heli.flight?.turret?;
    let mut parts = crate::door_gun::turned_parts(gun.aim).to_vec();
    if gun.door {
        parts.push(xmodel_runtime::TagRotation {
            tag: "spin_jnt".into(),
            angles: [0.0, 0.0, gun.spin],
        });
    }
    Some(parts)
}

pub(crate) fn scoped(runtime: &RoundScript) -> bool {
    runtime.players.values().any(|slot| {
        slot.piloting
            .as_ref()
            .is_some_and(|pilot| pilot.scope.is_some())
    })
}

fn see(world: &mut World, client: u32, name: &str) {
    let set_ms = players::now_ms(world) as i32;
    world
        .client_meta_mut(crate::ClientId(client))
        .view_effects
        .thermal_vision = Some(crate::VisionChange {
        name: name.into(),
        duration_ms: VISION_MS,
        set_ms,
    });
}

fn show_remote(world: &mut World, client: u32, weapon: &str) {
    natives::player::publish_client_dvar(
        world,
        client,
        crate::REMOTE_WEAPON_DVAR,
        weapon.to_owned(),
    );
}

pub(super) fn enter(world: &mut World, client: u32) -> Option<Scope> {
    let id = crate::ClientId(client);
    let flags = world.player(id)?.other_flags & THERMAL_FLAGS;
    let vision = world.client_meta(id)?.view_effects.thermal_vision.clone();
    show_remote(world, client, REMOTE);
    see(world, client, WHITE_HOT);
    world.player_mut(id)?.other_flags |= THERMAL_FLAGS;
    tell(
        world,
        client,
        "Fire: chain gun   Aim: missiles   Switch weapon: rockets or Hellfires   Melee: chase view",
    );
    Some(Scope {
        black_hot: false,
        flags,
        vision,
    })
}

pub(super) fn leave(world: &mut World, client: u32, scope: Scope) {
    let id = crate::ClientId(client);
    show_remote(world, client, "");
    if let Some(ps) = world.player_mut(id) {
        ps.other_flags = ps.other_flags & !THERMAL_FLAGS | scope.flags;
    }
    if world.client_meta(id).is_some() {
        world.client_meta_mut(id).view_effects.thermal_vision = scope.vision;
    }
}

pub(super) fn swap_polarity(world: &mut World, client: u32) {
    let Some(scope) = world
        .round_script
        .players
        .get_mut(&client)
        .and_then(|slot| slot.piloting.as_mut())
        .and_then(|pilot| pilot.scope.as_mut())
    else {
        return;
    };
    scope.black_hot = !scope.black_hot;
    let name = if scope.black_hot {
        BLACK_HOT
    } else {
        WHITE_HOT
    };
    see(world, client, name);
}

fn explode(world: &mut World, pilot: crate::ClientId, weapon: u32, origin: [f32; 3]) {
    let Some(life) = world.client_meta(pilot).map(|meta| meta.life_sequence) else {
        return;
    };
    let tick = world.step_request.as_ref().expect("step_request").tick;
    let [inner, outer] = BLAST_DAMAGE;
    crate::damage::apply_explosion_blast(
        world,
        tick,
        &crate::damage::ExplosionBlast {
            cone: None,
            origin,
            radius: BLAST_RADIUS,
            inner_damage: inner as f32,
            outer_damage: outer as f32,
            weapon,
            source: crate::DamageSource::Projectile(crate::ProjectileId(0)),
            attacker: crate::ProjectileOwner::Player {
                client: pilot,
                life,
            },
            killcam_entity_start_time: crate::level_time_ms(tick),
        },
    );
    crate::damage::apply_shared_glass_blast(world, tick, origin, inner, outer, BLAST_RADIUS);
}

pub(super) fn turn_barrels(world: &mut World, id: u64, held: bool) -> Result<(), String> {
    let now = players::now_ms(world) as i32;
    let Some(gun) = airframe_mut(world, id)
        .and_then(|frame| frame.turret.as_mut())
        .filter(|gun| gun.door)
    else {
        return Ok(());
    };
    let step = if held { MOMENTUM_STEP } else { -MOMENTUM_STEP };
    let momentum = gun.momentum;
    gun.momentum = (momentum + step).clamp(0.0, 1.0);
    gun.spin = (gun.spin + FULL_SPIN * gun.momentum) % 360.0;
    let turning = matches!(gun.whine, Whine::Up(_) | Whine::Steady);
    let whine = match (turning, held) {
        (false, true) => Whine::started(momentum),
        (true, false) => Whine::released(momentum),
        _ if now >= gun.next_whine_ms => gun.whine.next(),
        _ => return Ok(()),
    };
    gun.whine = whine;
    let Some((sound, lasts_ms)) = whine.sound() else {
        return Ok(());
    };
    gun.next_whine_ms = now + lasts_ms;
    let vehicle = Value::Object(id);
    audio::waits::play(world, &vehicle, &[Value::string(sound)], false)?;
    Ok(())
}

pub(super) fn operate(
    world: &mut World,
    id: u64,
    pilot: Option<crate::ClientId>,
    target: Option<Vec3>,
    trigger: bool,
) -> Result<(), String> {
    let Some((frame, gun)) = airframe(world, id).and_then(|frame| Some((frame, frame.turret?)))
    else {
        return Ok(());
    };
    if gun.door && frame.view != View::Door {
        return Ok(());
    }
    let carrier = pose(world, id).1;
    let axis = math_iw4::angles_to_axis(carrier).map(Vec3::from_array);
    let toward = |from: [f32; 3]| {
        target
            .and_then(|target| (target - Vec3::from_array(from)).try_normalize())
            .unwrap_or(axis[0])
    };
    let muzzle = turrets::muzzle(world, id);
    let view = pilot
        .filter(|_| gun.door)
        .and_then(|pilot| world.player(pilot))
        .map(|ps| ps.viewangles);
    let aim = match view {
        Some(view) => crate::door_gun::aim(view, carrier),
        None => {
            let aim = toward(muzzle);
            let local = math_iw4::vect_to_angles(axis.map(|axis| axis.dot(aim)));
            [local[0], local[1]]
        }
    };
    let now = players::now_ms(world) as i32;
    let interval = if gun.door {
        DOOR_SHOT_MS
    } else {
        world
            .combat_facts_for(gun.weapon)
            .ok_or("chain gun has no firing facts")?
            .fire_time_ms
            .max(1)
    };
    let firing = trigger && now >= gun.next_shot_ms;
    if let Some(gun) = airframe_mut(world, id).and_then(|frame| frame.turret.as_mut()) {
        gun.aim = aim;
        gun.muzzle = muzzle;
        if firing {
            gun.next_shot_ms = gun.next_shot_ms.max(now - crate::MATCH_TICK_MS as i32) + interval;
        }
    }
    if gun.door && trigger && world.script_fx_available(DOOR_SHELLS) {
        natives::engine::named_fx_on_tag(
            world,
            DOOR_SHELLS,
            &Value::Object(id),
            TURRET_TAG,
            entity_iw4::EntityEventKind::PLAY_FX_ON_TAG,
        )?;
    }
    if !firing {
        return Ok(());
    }
    let from = muzzle;
    let direction =
        natives::math::sample_shot_direction(world, toward(from), SPREAD_DEGREES)?.to_array();
    let (shot, impact) =
        turrets::fire_bullet_at(world, id, from, direction, gun.weapon, pilot, None)?;
    if let (true, Some(at), Some(pilot)) = (gun.door, impact, pilot) {
        explode(world, pilot, gun.weapon, at);
    }
    turrets::announce_shot(
        world,
        id,
        MUZZLE_TAG,
        turrets::Shot {
            id: shot,
            weapon: gun.weapon,
            origin: from,
            direction,
        },
        pilot.filter(|_| frame.view != View::Chase && !gun.door),
    );
    let shake = if gun.door {
        let at = presence::tag_world(world, id, TURRET_TAG).map_or(from, |(at, _)| at);
        Some((DOOR_SHAKE, DOOR_SHAKE_SECONDS, at, DOOR_SHAKE_RADIUS))
    } else {
        frame
            .gunning()
            .then_some((SHAKE, SHAKE_SECONDS, from, SHAKE_RADIUS))
    };
    if let Some((scale, seconds, at, radius)) = shake {
        let shake = [
            Value::Float(scale),
            Value::Float(seconds),
            Value::Vector(at),
            Value::Float(radius),
        ];
        natives::scene_effects::earthquake(world, &Value::Undefined, &shake)?;
    }
    Ok(())
}
