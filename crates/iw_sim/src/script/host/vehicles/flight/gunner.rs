use super::*;
use crate::script::host::natives;

const WEAPON: &str = "cobra_player_minigun_mp";
const EYE_TAG: &str = "tag_player";
const MUZZLE_TAG: &str = "tag_flash";
const WHITE_HOT: &str = "thermal_mp";
const BLACK_HOT: &str = "missilecam";
const VISION_MS: i32 = 500;
const THERMAL_FLAGS: u32 = 0x8 | 0x10;
const OVERLAYS: [&str; 2] = ["ac130_overlay_grain", "ac130_overlay_105mm"];
const GRAIN: f32 = 0.3;
const SPREAD_DEGREES: f32 = 0.5;
const SHAKE: f32 = 0.2;
const SHAKE_SECONDS: f32 = 0.5;
const SHAKE_RADIUS: f32 = 1000.0;

#[derive(Clone, Copy, Debug)]
pub(crate) struct ChinGun {
    weapon: u32,
    pub(super) eye: Vec3,
    aim: [f32; 2],
    next_shot_ms: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Scope {
    black_hot: bool,
    flags: u32,
    vision: Option<crate::VisionChange>,
    overlays: [Option<u64>; 2],
}

pub(super) fn mount(
    world: &mut World,
    id: u64,
    local: impl Fn([f32; 3]) -> Vec3,
) -> Option<ChinGun> {
    let weapon = crate::script_player::weapon_named(world, WEAPON).ok()?;
    world.combat_facts_for(weapon)?;
    presence::tag_world(world, id, MUZZLE_TAG)?;
    let (eye, _) = presence::tag_world(world, id, EYE_TAG)?;
    Some(ChinGun {
        weapon,
        eye: local(eye),
        aim: [0.0; 2],
        next_shot_ms: 0,
    })
}

pub(crate) fn turned_parts(heli: &Heli) -> Option<Vec<xmodel_runtime::TagRotation>> {
    let [pitch, yaw] = heli.flight?.chin?.aim;
    Some(
        [
            ("tag_turret", [0.0, yaw, 0.0]),
            ("tag_barrel", [pitch, 0.0, 0.0]),
        ]
        .map(|(tag, angles)| xmodel_runtime::TagRotation {
            tag: tag.into(),
            angles,
        })
        .into(),
    )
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

pub(super) fn enter(world: &mut World, client: u32) -> Option<Scope> {
    let id = crate::ClientId(client);
    let flags = world.player(id)?.other_flags & THERMAL_FLAGS;
    let vision = world.client_meta(id)?.view_effects.thermal_vision.clone();
    let overlays = OVERLAYS.map(|name| hud::full_screen(world, client, name).ok());
    if let Some(grain) = overlays[0] {
        hud::store_field(world, grain, "alpha", &Value::Float(GRAIN)).ok()?;
    }
    see(world, client, WHITE_HOT);
    world.player_mut(id)?.other_flags |= THERMAL_FLAGS;
    tell(
        world,
        client,
        "Fire: chain gun   Aim: missiles   Switch weapon: rockets or Hellfires   Use: white or black hot   Melee: chase view",
    );
    Some(Scope {
        black_hot: false,
        flags,
        vision,
        overlays,
    })
}

pub(super) fn leave(world: &mut World, client: u32, scope: Scope) {
    let id = crate::ClientId(client);
    for overlay in scope.overlays.into_iter().flatten() {
        hud::destroy(world, overlay);
    }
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

pub(super) fn operate(
    world: &mut World,
    id: u64,
    pilot: Option<crate::ClientId>,
    target: Option<Vec3>,
    trigger: bool,
) -> Result<(), String> {
    let Some((frame, gun)) = airframe(world, id).and_then(|frame| Some((frame, frame.chin?)))
    else {
        return Ok(());
    };
    let axis = math_iw4::angles_to_axis(pose(world, id).1).map(Vec3::from_array);
    let toward = |from: [f32; 3]| {
        target
            .and_then(|target| (target - Vec3::from_array(from)).try_normalize())
            .unwrap_or(axis[0])
    };
    let aim = toward(turrets::muzzle(world, id));
    let local = math_iw4::vect_to_angles(axis.map(|axis| axis.dot(aim)));
    let now = players::now_ms(world) as i32;
    let interval = world
        .combat_facts_for(gun.weapon)
        .ok_or("chain gun has no firing facts")?
        .fire_time_ms
        .max(1);
    let firing = trigger && now >= gun.next_shot_ms;
    if let Some(gun) = airframe_mut(world, id).and_then(|frame| frame.chin.as_mut()) {
        gun.aim = [local[0], local[1]];
        if firing {
            gun.next_shot_ms = gun.next_shot_ms.max(now - crate::MATCH_TICK_MS as i32) + interval;
        }
    }
    if !firing {
        return Ok(());
    }
    let from = turrets::muzzle(world, id);
    let direction =
        natives::math::sample_shot_direction(world, toward(from), SPREAD_DEGREES)?.to_array();
    let shot = turrets::fire_bullet(world, id, from, direction, gun.weapon, pilot, None)?;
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
        pilot.filter(|_| frame.view != View::Chase),
    );
    if frame.gunning() {
        let shake = [
            Value::Float(SHAKE),
            Value::Float(SHAKE_SECONDS),
            Value::Vector(from),
            Value::Float(SHAKE_RADIUS),
        ];
        natives::scene_effects::earthquake(world, &Value::Undefined, &shake)?;
    }
    Ok(())
}
