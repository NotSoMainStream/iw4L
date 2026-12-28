use super::*;
use crate::script::host::entity_damage::ObjectHit;
use entity_iw4::EntityEventKind;
use feel::Craft;

#[derive(Clone, Copy, Debug)]
struct Protection {
    health: i32,
    bullets: f32,
}
const LITTLE_BIRD: Protection = Protection {
    health: 1500,
    bullets: 0.3,
};
const APACHE: Protection = Protection {
    health: 1500,
    bullets: 0.3,
};
const HAWK: Protection = Protection {
    health: 1500,
    bullets: 0.3,
};
const WHITE: &str = "smoke/smoke_trail_white_heli";
const BLACK: &str = "smoke/smoke_trail_black_heli";

#[derive(Clone, Copy, Debug)]
pub(super) struct Armor {
    protection: Protection,
    health: f32,
    tag: &'static str,
    next_puff: i64,
    crash: Option<Crash>,
    smoke: Option<&'static str>,
}

pub(super) fn install(world: &mut World, id: u64, craft: Option<Craft>) -> Option<Armor> {
    if world.round_script.profile != asset_core::RuntimeProfile::Multiplayer
        || world.gsc_realm() != Some(asset_core::FamilyId::IW4)
    {
        return None;
    }
    let (protection, tag) = match craft? {
        Craft::LittleBird => (LITTLE_BIRD, "tag_engine"),
        Craft::Apache => (APACHE, "tag_engine_left"),
        Craft::BlackHawk => (HAWK, "tag_engine_left"),
    };
    world
        .round_script
        .set_object_field(id, "health", Value::Int(protection.health));
    Some(Armor {
        protection,
        health: protection.health as f32,
        tag,
        next_puff: 0,
        crash: None,
        smoke: None,
    })
}

pub(super) fn shield(world: &mut World, id: u64, client: Option<crate::ClientId>) {
    if let Some(model) = world
        .round_script
        .entities
        .get(&id)
        .and_then(|e| e.presence)
        && world
            .collision_owner(model)
            .is_some_and(|row| row.protected_client != client)
        && let Some(row) = world.collision_owner_mut(model)
    {
        row.protected_client = client;
    }
}

pub(super) fn update(world: &mut World, id: u64) {
    if airframe(world, id).is_none_or(|f| f.armor.is_none()) {
        return;
    }
    shield(world, id, pilot_of(world, id).map(crate::ClientId));
    let now = players::now_ms(world);
    let Some(armor) = airframe_mut(world, id).and_then(|frame| frame.armor.as_mut()) else {
        return;
    };
    let Some(name) = armor.smoke else {
        return;
    };
    if now < armor.next_puff {
        return;
    }
    armor.next_puff = now + 100;
    let tag = armor.tag;
    let origin = presence::tag_world(world, id, tag)
        .map_or_else(|| pose(world, id).0.to_array(), |(at, _)| at);
    puff(world, origin, name);
}

pub(super) fn puff(world: &mut World, origin: [f32; 3], name: &str) {
    let tick = world.step_request.as_ref().expect("step_request").tick;
    let index = world.effect_name_index(name);
    world.push_entity_event(
        tick,
        crate::EventAudience::All,
        EntityEventKind::PLAY_FX,
        crate::EntityEventPayload {
            number: i32::from(clipmap_iw4::trace::ENTITYNUM_WORLD),
            event_parm: i32::from(index),
            origin,
            direction: [0., 0., 1.],
            ..Default::default()
        },
    );
}

fn protected(world: &mut World, id: u64, attacker: &Value) -> bool {
    let pilot = pilot_of(world, id);
    if pilot.is_some_and(|p| crate::script_player::god_mode(world, crate::ClientId(p))) {
        return true;
    }
    let Some(owner) = pilot.or(world.round_script.vehicles[&id].owner) else {
        return false;
    };
    let source = world.round_script.player_client_of(attacker).or_else(|| {
        let Value::Object(object) = attacker else {
            return None;
        };
        let owner = world.round_script.object_field(*object, "owner");
        world.round_script.player_client_of(&owner)
    });
    let Some(source) = source else {
        return false;
    };
    if source == owner {
        return true;
    }
    let team = |client| {
        world
            .client_meta(crate::ClientId(client))
            .map(|m| m.client_state_team)
    };
    let same = team(owner).is_some_and(|t| {
        matches!(t, entity_iw4::TEAM_AXIS | entity_iw4::TEAM_ALLIES) && team(source) == Some(t)
    });
    same && !matches!(
        world.round_script.object_field(0, "friendlyfire"),
        Value::Int(1 | 3)
    )
}

pub(crate) fn apply(world: &mut World, id: u64, hit: &ObjectHit, weapon: &str) -> bool {
    let Some(mut armor) = airframe(world, id).and_then(|frame| frame.armor) else {
        return false;
    };
    if hit.amount <= 0 || armor.health <= 0.0 || protected(world, id, &hit.attacker) {
        return true;
    }
    let instant = matches!(
        weapon,
        "stinger_mp"
            | "javelin_mp"
            | "remotemissile_projectile_mp"
            | "ac130_105mm_mp"
            | "ac130_40mm_mp"
    );
    let share = match hit.means {
        "MOD_RIFLE_BULLET" | "MOD_PISTOL_BULLET" => armor.protection.bullets,
        _ => 1.0,
    };
    armor.health = if instant {
        0.0
    } else {
        (armor.health - hit.amount as f32 * share).max(0.0)
    };
    world
        .round_script
        .set_object_field(id, "health", Value::Int(armor.health.ceil() as i32));
    let lost = armor.protection.health as f32 - armor.health;
    let smoke = if armor.health <= 0.0 {
        let now = players::now_ms(world);
        let empty = pilot_of(world, id).is_none();
        let heli = world.round_script.vehicles.get_mut(&id).unwrap();
        heli.velocity = heli.velocity.map(|speed| speed * 0.6);
        heli.engine = None;
        armor.crash = Some(Crash {
            start: now,
            secondary: false,
            impact: if empty {
                Some(Impact::Parked)
            } else if instant {
                Some(Impact::Air)
            } else {
                None
            },
        });
        world.round_script.entities.get_mut(&id).unwrap().loop_sound =
            Some("cobra_helicopter_dying_loop".into());
        Some("fire/fire_smoke_trail_l")
    } else if lost >= 0.66 * armor.protection.health as f32 {
        Some(BLACK)
    } else if lost >= 0.33 * armor.protection.health as f32 {
        Some(WHITE)
    } else {
        None
    };
    if smoke != armor.smoke {
        armor.smoke = smoke;
        let sound = if armor.crash.is_some() {
            "cobra_helicopter_dying_layer"
        } else {
            "cobra_helicopter_hit"
        };
        let _ = natives::engine::play_sound_at(world, hit.point, sound);
    }
    airframe_mut(world, id).unwrap().armor = Some(armor);
    true
}

#[derive(Clone, Copy, Debug)]
enum Impact {
    Air,
    Parked,
    Surface(Vec3),
}

#[derive(Clone, Copy, Debug)]
struct Crash {
    start: i64,
    secondary: bool,
    impact: Option<Impact>,
}

pub(super) fn disabled(world: &World, id: u64) -> bool {
    airframe(world, id)
        .and_then(|frame| frame.armor)
        .and_then(|armor| armor.crash)
        .is_some()
}

fn effect(world: &mut World, at: Vec3, name: &str, sound: &str) {
    puff(world, at.to_array(), name);
    let _ = natives::engine::play_sound_at(world, at.to_array(), sound);
}

pub(super) fn fall(world: &mut World, id: u64) -> Option<physics::Motion> {
    let mut crash = airframe(world, id)?.armor?.crash?;
    let elapsed = players::now_ms(world) - crash.start;
    let (mut origin, mut angles) = pose(world, id);
    let mut velocity = Vec3::from_array(world.round_script.vehicles[&id].velocity);
    if crash.impact.is_none() {
        if let Ok((center, half)) = hull(world, id) {
            let start = origin + rotated(center, angles);
            velocity.z -= 800.0 * TICK_S;
            let end = start + velocity * TICK_S;
            let contact = sweep_hull(world, start, end, half, owner(world, id));
            angles[1] = math_iw4::angle_subtract(angles[1] + 180.0 * TICK_S, 0.0);
            angles[0] += (24.0 - angles[0]) * TICK_S * 2.0;
            angles[2] += (-35.0 - angles[2]) * TICK_S * 2.0;
            origin = start.lerp(end, contact.fraction) - rotated(center, angles);
            if contact.startsolid != 0 || contact.fraction < 1.0 {
                let normal = Vec3::from_array(contact.normal);
                let reach = normal.abs().dot(half);
                crash.impact = Some(Impact::Surface(
                    start.lerp(end, contact.fraction) - normal * (reach - 12.0).max(0.0),
                ));
            } else if elapsed >= 5000 {
                crash.impact = Some(Impact::Air);
            }
            if !crash.secondary && elapsed >= 450 {
                effect(
                    world,
                    start,
                    "explosions/helicopter_explosion_secondary_small",
                    "cobra_helicopter_secondary_exp",
                );
                crash.secondary = true;
            }
        } else {
            crash.impact = Some(Impact::Air);
        }
        airframe_mut(world, id)?.armor.as_mut()?.crash = Some(crash);
    }
    Some(physics::Motion {
        origin: origin.to_array(),
        angles,
        velocity: velocity.to_array(),
        notes: Vec::new(),
    })
}

pub(super) fn finish(world: &mut World, id: u64) {
    let Some(frame) = airframe(world, id) else {
        return;
    };
    let Some(impact) = frame.armor.and_then(|a| a.crash).and_then(|c| c.impact) else {
        return;
    };
    let (origin, angles) = pose(world, id);
    let air = matches!(impact, Impact::Air);
    let at = if let Impact::Surface(point) = impact {
        point
    } else if air {
        presence::tag_world(world, id, "tag_deathfx")
            .map_or(origin, |(pos, _)| Vec3::from_array(pos))
    } else {
        physics::bounds(world, id).map_or(origin, |(center, half)| {
            origin + rotated(center, angles) - Vec3::Z * (half.z - 12.0)
        })
    };
    let craft = frame.craft;
    let name = match (craft, air) {
        (Some(Craft::Apache), true) => "explosions/aerial_explosion_apache_mp",
        (Some(Craft::Apache), false) => "explosions/helicopter_explosion_apache",
        (Some(Craft::BlackHawk), true) => "explosions/aerial_explosion_heli_large",
        (Some(Craft::BlackHawk), false) => "explosions/helicopter_explosion",
        _ => "explosions/aerial_explosion_littlebird_mp",
    };
    effect(world, at, name, "cobra_helicopter_crash");
    let tick = world.step_request.as_ref().unwrap().tick;
    crate::damage::apply_explosion_blast(
        world,
        tick,
        &crate::damage::ExplosionBlast {
            cone: None,
            origin: at.to_array(),
            radius: 300.0,
            inner_damage: 250.0,
            outer_damage: 10.0,
            weapon: 0,
            source: crate::DamageSource::Projectile(crate::ProjectileId(0)),
            attacker: crate::ProjectileOwner::World,
            killcam_entity_start_time: crate::level_time_ms(tick),
        },
    );
    if let Some(client) = pilot_of(world, id) {
        let spot = exit_spot(world, id, REMOVE_DROP);
        release(world, client, spot);
        let victim = crate::ClientId(client);
        if spot.is_none() {
            crate::damage::apply_script_hit(
                world,
                tick,
                &crate::script::ScriptHit {
                    piece: None,
                    target: crate::script::HitTarget::Player(victim),
                    amount: 99999,
                    origin: origin.to_array(),
                    attacker: None,
                    attacker_entity: None,
                    inflictor: None,
                    means: "MOD_FALLING",
                    weapon: 0,
                    flags: 0,
                    hitloc: 0,
                },
            );
        } else if let Some(ps) = world.player_mut(victim) {
            ps.velocity = ((Vec3::from_array(ps.origin) - origin)
                .with_z(0.0)
                .normalize_or_zero()
                * 95.0)
                .to_array();
            let injury = (ps.health - 15).max(0);
            if injury > 0 {
                crate::script_player::finish_damage(world, victim, injury, None);
            }
        }
    }
    remove(world, id);
    if let Some(craft) = craft {
        wreck::scatter(world, craft, at, angles[1]);
    }
}
