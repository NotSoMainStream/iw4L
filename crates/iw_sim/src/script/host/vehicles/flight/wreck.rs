use super::*;
use feel::Craft;

#[derive(Clone, Debug)]
pub(crate) struct Wreck {
    parts: Vec<Part>,
    born: i64,
    next_puff: i64,
    fire: Option<u64>,
}

#[derive(Clone, Debug)]
struct Part {
    id: u64,
    center: Vec3,
    offset: Vec3,
    height: f32,
    velocity: Vec3,
    yaw: f32,
    spin: f32,
    landed: bool,
}

pub(super) fn scatter(world: &mut World, craft: Craft, at: Vec3, yaw: f32) {
    let models = asset_core::HELI_WRECKS[match craft {
        Craft::LittleBird => 0,
        Craft::Apache => 1,
        Craft::BlackHawk => 2,
    }];
    let now = players::now_ms(world);
    let mut parts = Vec::new();
    for (i, &model) in models.iter().enumerate() {
        let Some((mid, half)) = world
            .model_capability(model)
            .flatten()
            .and_then(|m| m.bounds.or(m.physics_bounds))
        else {
            continue;
        };
        let height = half[2].max(1.);
        let center = at + Vec3::Z * (height + 3.);
        let Ok(id) = world
            .round_script
            .create_entity(EntityKind::Spawned, "script_model")
        else {
            break;
        };
        let Ok(handle) = presence::spawn_presence(world, center.to_array()) else {
            world.round_script.delete_entity(id);
            break;
        };
        let number = world.gentity_number(handle);
        let runtime = &mut world.round_script;
        runtime.set_object_field(id, "model", Value::string(model));
        let entity = runtime.entities.get_mut(&id).unwrap();
        entity.presence = Some(handle);
        entity.solid = false;
        entity.contents = 0;
        entity.can_damage = false;
        if let Some(number) = number {
            entity.number = number;
        }
        let (angle, speed, lift, spin) = match i {
            0 => (0., 0., 0., 0.),
            1 => (15., 145., 155., 48.),
            2 => (165., 240., 220., -92.),
            3 => (-85., 210., 260., 370.),
            4 => (70., 260., 190., -198.),
            _ => (-25., 300., 175., 145.),
        };
        let part = Part {
            id,
            center,
            offset: Vec3::from_array(mid),
            height,
            velocity: rotated(Vec3::new(speed, 0., lift), [0., yaw + angle, 0.]),
            yaw,
            spin,
            landed: false,
        };
        part.place(runtime);
        parts.push(part);
    }
    if parts.is_empty() {
        return;
    }
    let runtime = &mut world.round_script;
    if runtime.wrecks.len() >= 4
        && let Some(old) = runtime.wrecks.pop_front()
    {
        if let Some(id) = old.fire {
            runtime.delete_entity(id);
        }
        for part in old.parts {
            runtime.delete_entity(part.id);
        }
    }
    runtime.wrecks.push_back(Wreck {
        parts,
        born: now,
        next_puff: now,
        fire: None,
    });
}

impl Part {
    fn place(&self, runtime: &mut RoundScript) {
        let angles = [0., self.yaw, 0.];
        let origin = self.center - rotated(self.offset, angles);
        runtime.set_object_field(self.id, "origin", Value::Vector(origin.to_array()));
        runtime.set_object_field(self.id, "angles", Value::Vector(angles));
    }

    fn step(&mut self, world: &mut World, age: i64) -> bool {
        if !world.round_script.entities.contains_key(&self.id) {
            return false;
        }
        if self.landed {
            return true;
        }
        self.velocity.z -= 800. * TICK_S;
        let end = self.center + self.velocity * TICK_S;
        let trace = sweep_hull(
            world,
            self.center,
            end,
            Vec3::new(3., 3., self.height),
            None,
        );
        if trace.startsolid != 0 || age > 6000 {
            world.round_script.delete_entity(self.id);
            return false;
        }
        self.center = self.center.lerp(end, trace.fraction);
        self.yaw += self.spin * TICK_S * trace.fraction;
        if trace.fraction < 1. {
            let normal = Vec3::from_array(trace.normal);
            self.center += normal * 0.2;
            if normal.z > 0.6 {
                self.landed = true;
            } else {
                self.velocity -= normal * (1.25 * self.velocity.dot(normal));
            }
        }
        self.place(&mut world.round_script);
        true
    }
}

pub(crate) fn advance(world: &mut World) {
    if world.round_script.wrecks.is_empty() {
        return;
    }
    let now = players::now_ms(world);
    let mut wrecks = std::mem::take(&mut world.round_script.wrecks);
    wrecks.retain_mut(|wreck| {
        let age = now - wreck.born;
        wreck.parts.retain_mut(|part| part.step(world, age));
        if (age >= 10000 || wreck.parts.is_empty())
            && let Some(id) = wreck.fire.take()
        {
            world.round_script.delete_entity(id);
        }
        let Some(body) = wreck.parts.first() else {
            return false;
        };
        if now >= wreck.next_puff && age < 30000 {
            let at = body.center.to_array();
            if body.landed && age < 10000 && wreck.fire.is_none() {
                wreck.fire = crate::script::host::entity_damage::destructible_effect(
                    world,
                    "fire/firelp_med_pm_nolight".into(),
                    at,
                    Vec3::X.to_array(),
                    Vec3::Z.to_array(),
                );
            }
            if age < 10000 && !body.landed {
                damage::puff(world, at, "fire/fire_smoke_trail_l");
            }
            damage::puff(
                world,
                at,
                if age < 16000 {
                    "smoke/smoke_trail_black_heli"
                } else {
                    "smoke/smoke_trail_white_heli"
                },
            );
            wreck.next_puff = now + 175 + (age / 1000).pow(2);
        }
        true
    });
    world.round_script.wrecks = wrecks;
}
