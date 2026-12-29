use super::*;
use crate::script::host::{animations, entities::EntityKind, natives, spawners};
use asset_core::ROPE_TREE;
mod rider;

pub(super) const ORDER: u32 = buttons::FRAG;
const CABIN: &str = "tag_detach";
const SEATS: [[&str; 2]; 6] = [
    ["bh_1_idle", "bh_1_drop"],
    ["bh_4_idle", "bh_4_drop"],
    ["bh_2_idle", "bh_2_drop"],
    ["bh_5_idle", "bh_5_drop"],
    ["bh_8_idle", "bh_8_drop"],
    ["bh_6_idle", "bh_6_drop"],
];
const ROPES: [[&str; 3]; 2] = [
    ["tag_fastrope_ri", "rope_test_ri", "bh_rope_drop_ri"],
    ["tag_fastrope_le", "rope_test", "bh_rope_drop_le"],
];
const SLIDE_SOUND: &str = "fastrope_loop_npc";
const LAND_SOUND: &str = "fastrope_end_npc";
const LANDED_WITHIN: f32 = 48.0;
const LEAST_DROP: f32 = 200.0;
const EXTRA_ROPE: f32 = 80.0;
const EVEN_GROUND: f32 = 120.0;
const PLAYER_WALL: u32 = 0x1_0000;
const FIRM_GROUND: u32 = crate::bullet_collision::MASK_PLAYER_SOLID
    & !(crate::bullet_collision::CONTENTS_BODY | PLAYER_WALL);
const STEADY_SPEED: f32 = 40.0;
const STEADY_TILT: f32 = 4.0;
const LAND_EARLY: f32 = 0.25;
const LAND_PATIENCE_MS: i64 = 2000;
const SOLDIERS_AT_ONCE: usize = 32;
const UNITS_PER_FOOT: f32 = 12.0;
const FARTHEST_MOVE: f32 = 1200.0;
const HEIGHT_MARGIN: f32 = 24.0;
const HEIGHT_PACE: f32 = 1.5;
const COILED: f32 = 1.7;
const STEADY_PATIENCE_MS: i64 = 10_000;
const NOT_RANK_AND_FILE: [&str; 12] = [
    "hero",
    "arab",
    "driver",
    "grabteam",
    "pilot",
    "vip",
    "casual",
    "wounded",
    "trans",
    "unarmed",
    "comrad",
    "riotshield",
];

#[derive(Clone, Copy, Debug)]
struct Man {
    body: u64,
    spawner: u64,
    luck: u32,
    sliding: bool,
    landed_ms: Option<i64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Phase {
    #[default]
    Riding,
    Steadying,
    Dropping,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Crew {
    men: [Option<Man>; 6],
    spawners: [Option<u64>; 6],
    ropes: [Option<u64>; 2],
    phase: Phase,
    rider: Option<rider::Rider>,
    ordered_ms: i64,
    pub(super) lift: f32,
}

impl Crew {
    pub(super) fn rappelling(&self) -> bool {
        self.rider.is_some()
    }

    pub(super) fn on_rope(&self) -> bool {
        self.rider.is_some_and(|rider| rider.sliding())
    }

    pub(super) fn holds_still(&self) -> bool {
        self.phase != Phase::Riding
    }

    pub(super) fn aboard(&self) -> usize {
        self.men.iter().flatten().count()
    }
}

fn crew_mut(world: &mut World, vehicle: u64) -> Option<&mut Crew> {
    airframe_mut(world, vehicle).map(|frame| &mut frame.crew)
}

fn soldier_types(world: &World) -> Vec<String> {
    let Some(program) = &world.round_script.program else {
        return Vec::new();
    };
    program
        .names
        .keys()
        .filter_map(|name| name.strip_prefix("aitype/ally_")?.strip_suffix("::main"))
        .filter(|name| !NOT_RANK_AND_FILE.iter().any(|other| name.contains(other)))
        .map(|name| format!("ally_{name}"))
        .collect()
}

pub(super) fn embark(world: &mut World, vehicle: u64) -> Result<(), String> {
    if world.round_script.profile != asset_core::RuntimeProfile::Campaign {
        return Err("soldiers ride along in the campaign only".into());
    }
    if !world.round_script.anim_trees.contains_key(ROPE_TREE) {
        return Err("the rope animations are not loaded".into());
    }
    let types = soldier_types(world);
    if types.is_empty() {
        return Err("this mission has no friendly soldiers".into());
    }
    disembark(world, vehicle);
    let mut crew = Crew::default();
    let mut failed = None;
    let first = natives::math::random(world) as usize;
    for (seat, [idle, _]) in SEATS.into_iter().enumerate() {
        let kind = &types[(first + seat) % types.len()];
        let spawner = match muster(world, vehicle, kind, seat) {
            Ok(spawner) => spawner,
            Err(error) => {
                failed = Some(error);
                continue;
            }
        };
        crew.spawners[seat] = Some(spawner);
        match recruit(world, vehicle, spawner, idle) {
            Ok(man) => crew.men[seat] = Some(man),
            Err(error) => failed = Some(error),
        }
    }
    *crew_mut(world, vehicle).ok_or("vehicle has no flight model")? = crew;
    diag::info!(
        Sim,
        "ropes: {} soldiers aboard, types {types:?}",
        crew.aboard()
    );
    match failed {
        Some(error) if crew.aboard() == 0 => Err(error),
        Some(error) => {
            diag::warn!(Sim, "ropes: a seat stays empty: {error}");
            Ok(())
        }
        None => Ok(()),
    }
}

fn run(world: &mut World, entry: &str, receiver: Value, args: Vec<Value>) -> Result<(), String> {
    let now = players::now_ms(world);
    run_now(world, entry, receiver, args, now).map_err(|error| error.to_string())
}

fn muster(world: &mut World, vehicle: u64, kind: &str, seat: usize) -> Result<u64, String> {
    let (origin, angles) = pose(world, vehicle);
    let classname = format!("actor_{kind}");
    let runtime = &mut world.round_script;
    let id = runtime.create_entity(EntityKind::Map, &classname)?;
    for (field, value) in [
        ("classname", Value::string(&classname)),
        ("code_classname", Value::string(&classname)),
        ("origin", Value::Vector(origin.to_array())),
        ("angles", Value::Vector([0.0, angles[1], 0.0])),
        ("spawnflags", Value::Int(1)),
        ("count", Value::Int(1)),
        ("script_char_index", Value::Int(seat as i32)),
        ("script_char_group", Value::string(kind)),
        ("script_nofriendlywave", Value::Int(1)),
    ] {
        runtime.set_object_field(id, field, value);
    }
    let enlisted = spawners::install_map_actor(runtime, id, &[]).and_then(|()| {
        run(
            world,
            &format!("aitype/{kind}::spawner"),
            Value::Object(id),
            vec![],
        )?;
        run(
            world,
            "maps/_spawner::spawn_prethink",
            Value::Object(id),
            vec![],
        )
    });
    if let Err(error) = enlisted {
        world.round_script.delete_entity(id);
        return Err(error);
    }
    Ok(id)
}

fn recruit(world: &mut World, vehicle: u64, spawner: u64, idle: &str) -> Result<Man, String> {
    let luck = world.round_script.vm.rng;
    run(
        world,
        "maps/_spawner::spawner_dronespawn",
        Value::level(),
        vec![Value::Object(spawner)],
    )?;
    let body = world
        .round_script
        .entities
        .iter()
        .filter(|(_, entity)| entity.kind == EntityKind::Drone)
        .map(|(id, _)| *id)
        .max()
        .filter(|id| world.round_script.object_field(*id, "spawner") == Value::Object(spawner))
        .ok_or("the soldier did not appear")?;
    let entity = world.round_script.entities.get_mut(&body).unwrap();
    entity.solid = false;
    entity.contents = 0;
    entity.can_damage = false;
    if let Err(error) = animations::ride(world, body, ROPE_TREE, idle, vehicle, CABIN) {
        world.round_script.delete_entity(body);
        return Err(error);
    }
    Ok(Man {
        body,
        spawner,
        luck,
        sliding: false,
        landed_ms: None,
    })
}

pub(super) fn disembark(world: &mut World, vehicle: u64) {
    let Some(crew) = crew_mut(world, vehicle).map(std::mem::take) else {
        return;
    };
    for id in crew.rider.iter().flat_map(rider::Rider::models) {
        world.round_script.delete_entity(id);
    }
    let men = crew.men.into_iter().flatten().map(|man| man.body);
    for id in men
        .chain(crew.ropes.into_iter().flatten())
        .chain(crew.spawners.into_iter().flatten())
    {
        if world.round_script.live(&id) {
            world.round_script.delete_entity(id);
        }
    }
}

pub(super) fn cancel_rider(world: &mut World, vehicle: u64) {
    let rider = crew_mut(world, vehicle).and_then(|crew| crew.rider.take());
    for id in rider.iter().flat_map(rider::Rider::models) {
        world.round_script.delete_entity(id);
    }
}

pub(super) fn order(world: &mut World, client: u32, vehicle: u64, join: bool) {
    let Some(frame) = airframe(world, vehicle).filter(|frame| frame.door_gun()) else {
        return;
    };
    let alone = world.round_script.profile != asset_core::RuntimeProfile::Campaign;
    if frame.crew.phase != Phase::Riding || (alone && !join) {
        return;
    }
    if join {
        if frame.view != View::Door {
            tell(world, client, "Switch to the side gun to fast-rope");
            return;
        }
        if world.round_script.players[&client]
            .piloting
            .as_ref()
            .is_some_and(|p| p.seat.is_some())
        {
            tell(world, client, "Cannot leave a scripted mission seat");
            return;
        }
        if !alone && frame.crew.aboard() == 0 {
            tell(world, client, "Land to pick up soldiers first");
            return;
        }
    }
    if !alone && frame.crew.aboard() == 0 {
        if !on_ground(world, vehicle) {
            tell(world, client, "Land to pick up more soldiers");
            return;
        }
        match embark(world, vehicle) {
            Ok(()) => tell(world, client, "Six soldiers are aboard"),
            Err(error) => tell(world, client, &format!("No soldiers: {error}")),
        }
        return;
    }
    let mut ordered = frame.crew;
    ordered.rider = join.then(|| rider::Rider::new(client));
    let clear = reach(world, vehicle, ordered).and_then(|_| {
        if join {
            rider::landing_spot(world, vehicle)?;
        }
        Ok(())
    });
    match clear {
        Ok(()) => {
            let now = players::now_ms(world);
            if let Some(crew) = crew_mut(world, vehicle) {
                crew.phase = Phase::Steadying;
                crew.ordered_ms = now;
                crew.rider = ordered.rider;
            }
            tell(world, client, "Hold still, ropes out");
        }
        Err(error) => tell(world, client, &error),
    }
}

fn on_ground(world: &mut World, vehicle: u64) -> bool {
    let Ok((center, half)) = hull(world, vehicle) else {
        return false;
    };
    let (origin, angles) = pose(world, vehicle);
    let at = origin + rotated(center, angles);
    let below = at - Vec3::Z * LANDED_WITHIN;
    sweep_hull(world, at, below, half, owner(world, vehicle)).fraction < 1.0
}

fn room(world: &World) -> usize {
    SOLDIERS_AT_ONCE.saturating_sub(world.round_script.actors.len())
}

fn reach(world: &mut World, vehicle: u64, crew: Crew) -> Result<f32, String> {
    if room(world) == 0 {
        return Err("Too many soldiers on the field; try again later".into());
    }
    let mut lowest = f32::NEG_INFINITY;
    let mut highest = f32::INFINITY;
    let mut grounds = [f32::INFINITY, f32::NEG_INFINITY];
    for clip in crew
        .men
        .iter()
        .zip(SEATS)
        .filter_map(|(man, [_, clip])| man.is_some().then_some(clip))
        .chain(crew.rider.map(|_| rider::CLIP))
    {
        let landing = landing(world, vehicle, clip)?;
        lowest = lowest.max(LEAST_DROP - landing.drop);
        grounds = [
            grounds[0].min(landing.ground.z),
            grounds[1].max(landing.ground.z),
        ];
        highest = highest.min(landing.full + EXTRA_ROPE - landing.drop);
    }
    if lowest > highest || grounds[1] - grounds[0] > EVEN_GROUND {
        return Err("The ground is too uneven for the ropes; move to an open spot".into());
    }
    let climb = 0.0f32.clamp(lowest, highest);
    let feet = (climb.abs() / UNITS_PER_FOOT).ceil();
    if climb < -FARTHEST_MOVE {
        return Err(format!("Too high for the ropes: descend {feet} feet"));
    }
    if climb == 0.0 {
        return Ok(0.0);
    }
    let easy = ((highest - lowest) * 0.5).min(HEIGHT_MARGIN);
    Ok(climb + easy.copysign(climb))
}

struct Landing {
    drop: f32,
    full: f32,
    ground: Vec3,
}

fn landing(world: &mut World, vehicle: u64, clip: &str) -> Result<Landing, String> {
    const NO_GROUND: &str = "No safe ground below the ropes";
    let clip = animations::clip(world, ROPE_TREE, clip)?;
    let (at, axis) =
        presence::tag_world(world, vehicle, CABIN).ok_or("the helicopter has no cabin")?;
    let level = math_iw4::angles_to_axis([0.0, math_iw4::axis_to_angles(axis)[1], 0.0]);
    let [Some(top), Some(bottom)] = [0.0, 1.0].map(|time| clip.absolute_delta(time)) else {
        return Err("the slide has no movement".into());
    };
    let ends = [top, bottom].map(|delta| Vec3::from_array(delta.world_pose(at, level).0));
    let full = ends[0].z - ends[1].z;
    let start = ends[1].with_z(ends[0].z);
    let below = start - Vec3::Z * REMOVE_DROP;
    let floor = sweep(
        world,
        start,
        below,
        PLAYER_MINS,
        PLAYER_MAXS,
        FIRM_GROUND,
        owner(world, vehicle),
    );
    if floor.startsolid != 0 || floor.fraction >= 1.0 || floor.normal[2] < 0.7 {
        return Err(NO_GROUND.into());
    }
    let ground = start.lerp(below, floor.fraction);
    Ok(Landing {
        drop: start.z - ground.z,
        full,
        ground,
    })
}

pub(super) fn advance(world: &mut World, vehicle: u64) -> Result<(), String> {
    let Some(frame) = airframe(world, vehicle) else {
        return Ok(());
    };
    match frame.crew.phase {
        Phase::Riding => Ok(()),
        Phase::Steadying => steady(world, vehicle, frame.crew),
        Phase::Dropping => slide(world, vehicle, frame.crew),
    }
}

fn steady(world: &mut World, vehicle: u64, mut crew: Crew) -> Result<(), String> {
    let [pitch, _, roll] = pose(world, vehicle).1;
    let tilt = [pitch, roll]
        .map(|angle| math_iw4::angle_subtract(angle, 0.0).abs())
        .into_iter()
        .fold(0.0, f32::max);
    let waited = players::now_ms(world) - crew.ordered_ms;
    let climb = reach(world, vehicle, crew).and_then(|climb| {
        if waited > STEADY_PATIENCE_MS {
            Err("No room to hover here".into())
        } else {
            Ok(climb)
        }
    });
    match climb {
        Ok(climb) => {
            crew.lift = (climb * HEIGHT_PACE / CLIMB_SPEED).clamp(-1.0, 1.0);
            let speed = world.round_script.vehicles[&vehicle].speed;
            if climb == 0.0 && speed <= STEADY_SPEED && tilt <= STEADY_TILT {
                return throw(world, vehicle, crew);
            }
        }
        Err(error) => {
            crew.phase = Phase::Riding;
            crew.rider = None;
            crew.lift = 0.0;
            if let Some(client) = pilot_of(world, vehicle) {
                tell(world, client, &error);
            }
        }
    }
    if let Some(slot) = crew_mut(world, vehicle) {
        *slot = crew;
    }
    Ok(())
}

fn attach(
    world: &mut World,
    vehicle: u64,
    tag: &str,
    model: &str,
    clip: &str,
    skip: f32,
) -> Result<u64, String> {
    let (origin, _) = presence::tag_world(world, vehicle, tag)
        .ok_or_else(|| format!("the helicopter has no {tag}"))?;
    let id = world
        .round_script
        .create_entity(EntityKind::Spawned, "script_model")?;
    let presence = match presence::spawn_presence(world, origin) {
        Ok(presence) => presence,
        Err(error) => {
            world.round_script.delete_entity(id);
            return Err(error);
        }
    };
    let number = world.gentity_number(presence);
    let runtime = &mut world.round_script;
    runtime.set_object_field(id, "origin", Value::Vector(origin));
    runtime.set_object_field(id, "angles", Value::Vector([0.0; 3]));
    runtime.set_object_field(id, "model", Value::string(model));
    let entity = runtime.entities.get_mut(&id).unwrap();
    entity.presence = Some(presence);
    entity.solid = false;
    entity.contents = 0;
    entity.can_damage = false;
    if let Some(number) = number {
        entity.number = number;
    }
    if let Err(err) = animations::ride(world, id, ROPE_TREE, clip, vehicle, tag)
        .and_then(|()| animations::skip(world, id, ROPE_TREE, clip, skip))
    {
        world.round_script.delete_entity(id);
        return Err(err);
    }
    Ok(id)
}

fn throw(world: &mut World, vehicle: u64, mut crew: Crew) -> Result<(), String> {
    let alone = crew.aboard() == 0;
    let skip = if alone { COILED } else { 0.0 };
    for (side, [tag, model, clip]) in ROPES.into_iter().enumerate() {
        let id = attach(world, vehicle, tag, model, clip, skip)?;
        crew_mut(world, vehicle).unwrap().ropes[side] = Some(id);
        crew.ropes[side] = Some(id);
    }
    let room = room(world);
    for (man, drop) in crew
        .men
        .iter_mut()
        .zip(SEATS)
        .filter_map(|(man, [_, drop])| Some((man.as_mut()?, drop)))
        .take(room)
    {
        man.sliding = true;
        animations::ride(world, man.body, ROPE_TREE, drop, vehicle, CABIN)?;
        if let Some(entity) = world.round_script.entities.get_mut(&man.body) {
            entity.loop_sound = Some(SLIDE_SOUND.into());
        }
    }
    if room < crew.aboard()
        && let Some(client) = pilot_of(world, vehicle)
    {
        let left = crew.aboard() - room;
        tell(
            world,
            client,
            &format!("Too many soldiers on the field; {left} stay aboard for now"),
        );
    }
    if let Some(rider) = &mut crew.rider {
        rider.begin(world, vehicle, if alone { rider::QUEUE } else { 0.0 })?;
    }
    crew.phase = Phase::Dropping;
    crew.lift = 0.0;
    if let Some(slot) = crew_mut(world, vehicle) {
        *slot = crew;
    }
    slide(world, vehicle, crew)
}

fn slide(world: &mut World, vehicle: u64, mut crew: Crew) -> Result<(), String> {
    let now = players::now_ms(world);
    for (slot, [_, drop]) in crew.men.iter_mut().zip(SEATS) {
        let Some(man) = slot.as_mut().filter(|man| man.sliding) else {
            continue;
        };
        if !world.round_script.live(&man.body) {
            *slot = None;
            continue;
        }
        let landing = landing(world, vehicle, drop).ok();
        if let Some(landing) = &landing {
            animations::shorten_drop(world, man.body, landing.full - landing.drop);
        }
        if animations::seconds_left(world, man.body, ROPE_TREE, drop)? > LAND_EARLY {
            continue;
        }
        let since = *man.landed_ms.get_or_insert(now);
        match enlist(world, *man, landing.map(|landing| landing.ground)) {
            Ok(true) => *slot = None,
            Ok(false) if now - since < LAND_PATIENCE_MS => {}
            result => {
                diag::warn!(Sim, "ropes: a soldier could not join the fight: {result:?}");
                world.round_script.delete_entity(man.body);
                *slot = None;
            }
        }
    }
    for (slot, [_, _, clip]) in crew.ropes.iter_mut().zip(ROPES) {
        let Some(rope) = *slot else { continue };
        if !world.round_script.live(&rope) {
            *slot = None;
        } else if animations::seconds_left(world, rope, ROPE_TREE, clip)? <= 0.0 {
            world.round_script.delete_entity(rope);
            *slot = None;
        }
    }
    if let Some(rider) = &mut crew.rider
        && !rider.advance(world, vehicle, crew.ropes[0])?
    {
        crew.rider = None;
    }
    let sliding = crew.rappelling() || crew.men.iter().flatten().any(|man| man.sliding);
    if !sliding && crew.ropes.iter().all(Option::is_none) {
        crew.phase = Phase::Riding;
    }
    if let Some(slot) = crew_mut(world, vehicle) {
        *slot = crew;
    }
    Ok(())
}

fn enlist(world: &mut World, man: Man, ground: Option<Vec3>) -> Result<bool, String> {
    let (stand, angles) = pose(world, man.body);
    let at = ground.map_or(stand, |ground| stand.with_z(ground.z)) + Vec3::Z;
    let runtime = &mut world.round_script;
    runtime.set_object_field(man.spawner, "origin", Value::Vector(at.to_array()));
    runtime.set_object_field(man.spawner, "angles", Value::Vector([0.0, angles[1], 0.0]));
    runtime.set_object_field(man.spawner, "count", Value::Int(1));
    let luck = std::mem::replace(&mut runtime.vm.rng, man.luck);
    let soldier = spawners::spawn_now(world, man.spawner);
    world.round_script.vm.rng = luck;
    let Value::Object(soldier) = soldier? else {
        return Ok(false);
    };
    let mut alike = |field| {
        world.round_script.object_field(soldier, field)
            == world.round_script.object_field(man.body, field)
    };
    if !alike("model") || !alike("headmodel") || !alike("weapon") {
        diag::warn!(Sim, "ropes: a soldier changed his looks on landing");
    }
    diag::info!(
        Sim,
        "ropes: a soldier landed at {at:.0}, {} actors",
        world.round_script.actors.len()
    );
    world.round_script.delete_entity(man.body);
    audio::waits::play(
        world,
        &Value::Object(soldier),
        &[Value::string(LAND_SOUND)],
        false,
    )?;
    Ok(true)
}
