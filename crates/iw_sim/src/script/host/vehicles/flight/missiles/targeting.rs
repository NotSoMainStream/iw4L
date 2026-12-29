use super::*;
use crate::{ClientId, ClientLifecycle, ClientSnapshotMeta, WeaponLock};

const SPAWN_GRACE_MS: i32 = 5000;
const LOCK_RANGE: f32 = 384.0;
const TRACKING: u8 = 1;
const LOCKED: u8 = 2;

#[derive(Clone, Copy, Debug)]
pub(super) struct Marker {
    center: Vec3,
    locked: bool,
}

fn opponents(world: &World, pilot: ClientId, now: i32) -> impl Iterator<Item = (u64, Vec3)> {
    let team = world.client_state_team(pilot).unwrap_or(0);
    world.client_ids_sorted().into_iter().filter_map(move |id| {
        let meta = world.client_meta(id)?;
        let ps = world.player(id)?;
        if id == pilot
            || meta.lifecycle != ClientLifecycle::Alive
            || ps.health <= 0
            || (team != 0 && team == meta.client_state_team)
            || ps.perks[0] & playerstate_iw4::PERK_COLDBLOODED != 0
            || now.wrapping_sub(meta.item_use_spawn_ms) <= SPAWN_GRACE_MS
        {
            return None;
        }
        let object = world.round_script.players.get(&id.0)?.object;
        Some((object, Vec3::from_array(ps.origin)))
    })
}

fn soldiers(runtime: &mut RoundScript, pilot: ClientId) -> impl Iterator<Item = (u64, Vec3)> {
    let origin = runtime.symbol("origin");
    let hidden = 1u64.checked_shl(pilot.0).unwrap_or(0);
    let team = runtime
        .players
        .get(&pilot.0)
        .and_then(|slot| runtime.sentients.get(&slot.object))
        .map_or(0, |sentient| sentient.team);
    let runtime = &*runtime;
    runtime.actors.iter().filter_map(move |(&id, actor)| {
        let entity = runtime.entities.get(&id)?;
        let other = runtime.sentients.get(&id)?.team;
        if !actor.alive
            || actor.delayed_death
            || !actor.physics_initialized
            || entity.hidden
            || entity.hidden_from & hidden != 0
            || !matches!(other, 1..=3)
            || !matches!(team, 1..=3)
            || team == other
        {
            return None;
        }
        let Value::Vector(point) = runtime.vm.objects.get(&id)?.get(&origin)? else {
            return None;
        };
        Some((id, Vec3::from_array(*point)))
    })
}

pub(super) fn acquire(
    world: &mut World,
    pilot: ClientId,
    impact: Vec3,
    now: i32,
) -> Option<Marker> {
    let view = world.client_meta(pilot)?.linked_weapon_view?;
    let eye = Vec3::from_array(view.origin);
    let forward = Vec3::from_array(math_iw4::angle_vectors(world.player(pilot)?.viewangles).0);
    let distance = |(id, point): (u64, Vec3)| {
        ((point - eye).dot(forward) > 0.0).then_some((id, point, point.distance_squared(impact)))
    };
    let nearest =
        |a: &(u64, Vec3, f32), b: &(u64, Vec3, f32)| a.2.total_cmp(&b.2).then(a.0.cmp(&b.0));
    let (id, position, distance_sq) =
        if world.round_script.profile == asset_core::RuntimeProfile::Campaign {
            soldiers(&mut world.round_script, pilot)
                .filter_map(distance)
                .min_by(nearest)
        } else {
            opponents(world, pilot, now)
                .filter_map(distance)
                .min_by(nearest)
        }?;
    let locked = distance_sq < LOCK_RANGE * LOCK_RANGE
        && natives::engine::damage_cone_visible(world, id, impact.to_array());
    Some(Marker {
        center: position + Vec3::Z * 30.0,
        locked,
    })
}

fn for_view(world: &World, client: ClientId) -> Option<WeaponLock> {
    let pilot = world
        .round_script
        .players
        .get(&client.0)?
        .piloting
        .as_ref()?;
    let frame = airframe(world, pilot.vehicle)?;
    if !frame.gunning() {
        return None;
    }
    let Some(marker) = frame.racks.tracking else {
        return Some(WeaponLock::default());
    };
    let view = world.client_meta(client)?.linked_weapon_view?;
    let ps = world.player(client)?;
    let player_eye = Vec3::from_array(ps.origin) + Vec3::Z * ps.view_height_current;
    let from_camera = marker.center - Vec3::from_array(view.origin);
    Some(WeaponLock {
        weapon: ps.weapon,
        flags: if marker.locked {
            TRACKING | LOCKED
        } else {
            TRACKING
        },
        target: (player_eye + from_camera).to_array(),
        ..Default::default()
    })
}

pub(crate) fn publish(world: &World, clients: &mut [(ClientId, ClientSnapshotMeta)]) {
    for (id, meta) in clients {
        if meta.linked_weapon_view.is_some()
            && meta.lifecycle == ClientLifecycle::Alive
            && let Some(lock) = for_view(world, *id)
        {
            meta.weapon_lock = lock;
        }
    }
}
