use super::*;

const AI_AXIS: i32 = 1;
const AI_ALLIES: i32 = 2;
const AI_NEUTRAL: i32 = 4;
pub(super) const NOT_PLAYER: i32 = 8;
const VEHICLE: i32 = 16;

pub(super) struct Guest {
    pub object: u64,
    pub flag: i32,
    pub mins: [f32; 3],
    pub maxs: [f32; 3],
}

pub(super) fn guests(world: &mut World) -> Vec<Guest> {
    let runtime = &mut world.round_script;
    if runtime.profile != asset_core::RuntimeProfile::Campaign {
        return Vec::new();
    }
    let triggers: Vec<u64> = runtime
        .entities
        .iter()
        .filter(|(_, entity)| fires(&entity.classname).is_some())
        .map(|(object, _)| *object)
        .collect();
    let invited = triggers.into_iter().fold(0, |flags, trigger| {
        flags | integer(runtime, trigger, "spawnflags")
    });
    let actors: Vec<(u64, i32)> = runtime
        .actors
        .iter()
        .filter(|(_, actor)| actor.alive)
        .filter_map(|(object, _)| {
            let flag = match runtime.sentients.get(object)?.team {
                1 => AI_AXIS,
                2 => AI_ALLIES,
                _ => AI_NEUTRAL,
            };
            (invited & flag != 0).then_some((*object, flag))
        })
        .collect();
    let mut guests: Vec<Guest> = actors
        .into_iter()
        .filter_map(|(object, flag)| {
            let Value::Vector(origin) = runtime.object_field(object, "origin") else {
                return None;
            };
            let (mins, maxs) = super::super::actors::spatial::ACTOR_BOUNDS.abs_bounds(origin);
            Some(Guest {
                object,
                flag,
                mins,
                maxs,
            })
        })
        .collect();
    if invited & VEHICLE != 0 {
        guests.extend(
            super::super::vehicles::mission_boxes(world)
                .into_iter()
                .map(|(object, mins, maxs)| Guest {
                    object,
                    flag: VEHICLE,
                    mins,
                    maxs,
                }),
        );
    }
    guests
}

pub(super) fn flags(runtime: &mut RoundScript, trigger: u64) -> i32 {
    if runtime.profile == asset_core::RuntimeProfile::Campaign {
        integer(runtime, trigger, "spawnflags")
    } else {
        0
    }
}
