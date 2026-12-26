use super::*;

const GRENADE_LINGER_MS: i64 = 300;

pub(super) fn grenade_linger(runtime: &crate::script::RoundScript) -> Option<i64> {
    (runtime.profile == asset_core::RuntimeProfile::Campaign).then_some(GRENADE_LINGER_MS)
}

pub(super) fn launch_ownerless(
    world: &mut World,
    weapon: u32,
    start: [f32; 3],
    end: [f32; 3],
) -> Result<Value, String> {
    let launch = crate::ProjectileLaunch {
        tick: world.step_request.as_ref().expect("step_request").tick,
        origin: start,
        angles: math_iw4::vect_to_angles(std::array::from_fn(|i| end[i] - start[i])),
        owner_velocity: [0.0; 3],
        combat_seed: world.combat_rng_mut().next_u32(),
    };
    let owner = crate::ProjectileOwner::World;
    let projectile = crate::missile::launch_owned(world, owner, weapon, launch, 0.0)?;
    Ok(Value::Object(adopt(world, &projectile, "rocket")?))
}

pub(super) fn raise_projectile_impacts(world: &mut World) {
    if world.round_script.profile != asset_core::RuntimeProfile::Campaign {
        return;
    }
    for impact in world.projectile_impacts().to_vec() {
        let crate::ProjectileOwner::Player { client, .. } = impact.owner else {
            continue;
        };
        let Some(facts) = world
            .equipment_facts_for(impact.weapon)
            .filter(|facts| facts.explosion_inner_damage != 0)
        else {
            continue;
        };
        let player = super::super::players::player_object(world, client.0);
        if player == Value::Undefined {
            continue;
        }
        let weapon = super::super::players::script_weapon(world, client.0, impact.weapon);
        let args = vec![
            weapon_name(world, weapon),
            Value::Vector(impact.origin),
            Value::Float(facts.explosion_radius as f32),
        ];
        raise(world, player, "projectile_impact", args);
    }
}
