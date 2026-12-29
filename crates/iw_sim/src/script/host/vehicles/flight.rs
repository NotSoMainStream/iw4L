use super::*;
use crate::bullet_collision::PartSelection;
use crate::match_state::ScriptControls;
use crate::script::host::players::links::{self, GroundReference};
use crate::script::host::players::{self, LinkView, PlayerLink, PlayerSlot};
use crate::script::host::{audio, guidance, hud, natives, presence, turrets, weapons};
use glam::Vec3;
use playerstate_iw4::buttons;

pub(crate) mod damage;
pub mod feel;
pub(crate) mod gunner;
pub(crate) mod missiles;
mod panel;
mod ropes;
mod stock;
pub(crate) mod wreck;

const CRUISE_SPEED: f32 = 110.0 * MPH;
const BOOST_SPEED: f32 = 200.0 * MPH;
const CLIMB_SPEED: f32 = 720.0;
const ACCEL: f32 = 960.0;
const CLIMB_ACCEL: f32 = 960.0;
const UNPILOTED_SINK: f32 = 160.0;
const LANDING_MARGIN: f32 = 48.0;
const YAW_LIMITS: [f32; 3] = [120.0, 240.0, 240.0];
const PITCH_LIMITS: [f32; 3] = [90.0, 180.0, 180.0];
const ROLL_LIMITS: [f32; 3] = [45.0, 90.0, 60.0];
const MAX_TILT: f32 = 20.0;
const AIM_TILT_START: f32 = 5.0;
const AIM_TILT_CATCH_UP: f32 = 2.0;
const MAX_AIM_TILT: f32 = 30.0;
const AIM_TILT_CLEARANCE: f32 = 200.0;
const CEILING: f32 = 6000.0;
const HOVER_CLEARANCE: f32 = 4.0;

const HULL_HALF_WIDTH: f32 = 72.0;
const SPAWN_HEIGHT: f32 = 300.0;
const SEATED_SPAWN_HEIGHT: f32 = 8.0;
const SEATED_SPAWN_STEP: f32 = 32.0;
const SEATED_SPAWN_STEPS: usize = 48;
const BOARD_MARGIN: f32 = 70.0;
const EXIT_DISTANCE: f32 = 120.0;
const EXIT_CLEARANCE: f32 = 40.0;
const BODY_SHARE_OF_SPAN: f32 = 0.25;
const EXIT_DROP: f32 = 120.0;
const REMOVE_DROP: f32 = 16384.0;
const CAMERA_DISTANCE: f32 = 300.0;
const CAMERA_LENGTHS: f32 = 1.5;
const CAMERA_HEIGHTS: f32 = 1.55;
const CAMERA_PITCH: f32 = 80.0;
const SEAT_BELOW_CENTER: f32 = 40.0;
const RIDE_LINKS: usize = 8;
const PLAYER_MINS: [f32; 3] = [-15.0, -15.0, 0.0];
const PLAYER_MAXS: [f32; 3] = [15.0, 15.0, 70.0];
const MASK_PLAYER_SOLID: u32 = 0x0281_0011;
const USE: u32 = buttons::USE | buttons::USE_RELOAD;
const SWITCH_VIEW: u32 = buttons::MELEE_CHARGE;
const FIRE_GUNS: u32 = buttons::ATTACK;
const FIRE_ROCKETS: u32 = buttons::THROW;
const SPIN_BARRELS: u32 = buttons::THROW;
const FIRING_ARC: f32 = 40.0;
const PILOT_TAGS: [&str; 3] = ["tag_pilot1", "tag_driver", "tag_pilot"];
const EYE_FROM_SEAT: Vec3 = Vec3::new(-8.0, 0.0, 23.5);
const GUNSHIP_EYE_FROM_SEAT: Vec3 = Vec3::new(-3.8, 0.0, 19.4);
const GUNSHIP_PILOT: &str = "tag_driver";
const GUN_WEAPONS: [&str; 2] = ["minigun_littlebird_spinnup", "minigun_littlebird"];
const GUN_MOUNTS: [(&str, &str); 2] = [
    (
        "tag_minigun_attach_left",
        "vehicle_little_bird_minigun_left",
    ),
    (
        "tag_minigun_attach_right",
        "vehicle_little_bird_minigun_right",
    ),
];
const GUN_SPIN_UP: &str = "littlebird_gatling_spinup";
const GUN_SPIN_DOWN: &str = "littlebird_gatling_cooldown";
const GUN_FIRE_LOOP: &str = "littlebird_gatling_fire";

const HELICOPTER_NAMES: [&str; 10] = [
    "littlebird",
    "blackhawk",
    "pavelow",
    "cobra",
    "apache",
    "mi17",
    "mi28",
    "hind",
    "ch46",
    "helicopter",
];
const BLACK_HAWK: &str = "vehicle_blackhawk_minigun_hero";
const GUNSHIP: &str = "apache";
const GUNSHIP_DEFINITION: &str = "cobra_minigun_mp";
const PART_NAMES: [&str; 10] = [
    "destroy", "_dest_", "_dst", "_d_", "piece", "wreck", "crash", "rotor", "blade", "minigun",
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum View {
    Chase,
    Cockpit,
    Gunner,
    Door,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Airframe {
    ceiling: f32,
    grounded: bool,
    view: View,
    eye: Option<Vec3>,
    turret: Option<gunner::MountedGun>,
    guns: [Option<u64>; 2],
    trigger: bool,
    racks: missiles::Racks,
    craft: Option<feel::Craft>,
    trail: Vec3,
    crew: ropes::Crew,
    armor: Option<damage::Armor>,
}

impl Airframe {
    fn armed(&self) -> bool {
        self.racks.loaded() || self.turret.is_some() || self.guns.iter().any(Option::is_some)
    }

    fn door_gun(&self) -> bool {
        self.turret.is_some_and(|gun| gun.door)
    }

    fn aims_outside(&self) -> bool {
        !self.door_gun() || self.racks.loaded()
    }

    fn gunning(&self) -> bool {
        self.view == View::Gunner
    }

    fn next_view(&self) -> View {
        let cockpit = self.eye.map(|_| View::Cockpit);
        let gunner = self
            .turret
            .map(|gun| if gun.door { View::Door } else { View::Gunner });
        match self.view {
            View::Chase => cockpit.or(gunner),
            View::Cockpit => gunner,
            View::Gunner | View::Door => None,
        }
        .unwrap_or(View::Chase)
    }

    fn camera(&self) -> Option<Vec3> {
        match self.view {
            View::Chase => None,
            View::Cockpit => self.eye,
            View::Door | View::Gunner => self.turret.map(|gun| gun.eye),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pilot {
    pub(crate) vehicle: u64,
    boarded_from: Option<Vec3>,
    damageable: Option<bool>,
    seat: Option<PlayerLink>,
    ground: GroundReference,
    weapons_disabled: bool,
    usability_disabled: bool,
    viewmodel_hidden: bool,
    sights: [Option<u64>; 2],
    panel: Option<panel::Panel>,
    scope: Option<gunner::Scope>,
    lased: Vec<Value>,
}

impl Pilot {
    fn hide_from_mission(&mut self, controls: &mut ScriptControls) {
        self.weapons_disabled = std::mem::replace(&mut controls.weapons_disabled, true);
        self.usability_disabled = std::mem::replace(&mut controls.usability_disabled, true);
        self.viewmodel_hidden = std::mem::replace(&mut controls.viewmodel_hidden, true);
    }

    fn show_to_mission(&self, controls: &mut ScriptControls) {
        controls.weapons_disabled = self.weapons_disabled;
        controls.usability_disabled = self.usability_disabled;
        controls.viewmodel_hidden = self.viewmodel_hidden;
    }

    pub(crate) fn mission_entities(&self) -> impl Iterator<Item = u64> + '_ {
        let seat = self.seat.as_ref().map(|seat| seat.parent);
        seat.into_iter().chain(self.ground.entity)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Stick {
    forward: f32,
    right: f32,
    climb: f32,
    boost: bool,
    slow: bool,
    course: f32,
    yaw: Option<f32>,
    yaw_input: f32,
    nose_down: f32,
}

fn squash(name: &str) -> String {
    name.to_ascii_lowercase().replace(['_', '-'], "")
}

fn helicopter_rank(name: &str) -> Option<usize> {
    if name.eq_ignore_ascii_case(BLACK_HAWK) {
        return HELICOPTER_NAMES
            .iter()
            .position(|kind| *kind == "blackhawk");
    }
    let lower = name.to_ascii_lowercase();
    if !lower.starts_with("vehicle_") || PART_NAMES.iter().any(|part| lower.contains(part)) {
        return None;
    }
    let squashed = squash(name);
    HELICOPTER_NAMES
        .iter()
        .position(|kind| squashed.contains(kind))
}

pub(crate) fn helicopter_models<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut models: Vec<_> = names
        .filter_map(|name| {
            let unarmed = !name.to_ascii_lowercase().contains("armed");
            Some((helicopter_rank(name)?, unarmed, name.len(), name.to_owned()))
        })
        .collect();
    models.sort();
    models.into_iter().map(|(.., name)| name).collect()
}

pub(crate) fn choose_model(models: &[String], requested: &str) -> Result<String, String> {
    let listed = || {
        if models.is_empty() {
            "this level loads no helicopter models".to_owned()
        } else {
            format!("this level loads: {}", models.join(", "))
        }
    };
    if requested.is_empty() {
        return models
            .iter()
            .find(|name| helicopter_rank(name) == Some(0))
            .cloned()
            .ok_or_else(|| format!("no Little Bird model here; {}", listed()));
    }
    let wanted = squash(requested);
    if wanted == "blackhawk" {
        return models
            .iter()
            .find(|name| name.eq_ignore_ascii_case(BLACK_HAWK))
            .cloned()
            .ok_or_else(|| "the gunner Black Hawk requires the dcburning campaign zone".into());
    }
    models
        .iter()
        .find(|name| name.eq_ignore_ascii_case(requested))
        .or_else(|| {
            models
                .iter()
                .filter(|name| {
                    helicopter_rank(name).is_some_and(|rank| HELICOPTER_NAMES[rank] == wanted)
                })
                .min_by_key(|name| !name.ends_with("_mp"))
        })
        .cloned()
        .ok_or_else(|| format!("`{requested}` is not a flyable model; {}", listed()))
}

fn tell(world: &mut World, client: u32, text: &str) {
    let _ = hud::print(world, Some(client), false, &[Value::string(text)]);
}

fn owner(world: &World, id: u64) -> Option<crate::AuthorityModelOwner> {
    world
        .round_script
        .entities
        .get(&id)?
        .presence
        .map(crate::AuthorityModelOwner::ScriptModel)
}

fn pose(world: &mut World, id: u64) -> (Vec3, [f32; 3]) {
    let runtime = &mut world.round_script;
    (
        Vec3::from_array(vec_field(runtime, id, "origin")),
        vec_field(runtime, id, "angles"),
    )
}

fn hull(world: &mut World, id: u64) -> Result<(Vec3, Vec3), String> {
    let (center, half) = physics::bounds(world, id)?;
    Ok((
        center,
        Vec3::new(
            half.x.min(HULL_HALF_WIDTH),
            half.y.min(HULL_HALF_WIDTH),
            half.z,
        ),
    ))
}

fn sweep(
    world: &World,
    start: Vec3,
    end: Vec3,
    mins: [f32; 3],
    maxs: [f32; 3],
    tracemask: u32,
    exclude: Option<crate::AuthorityModelOwner>,
) -> clipmap_iw4::trace::Trace {
    world.trace_world_box_except(
        movement_iw4::GroundTraceInput {
            start: start.to_array(),
            end: end.to_array(),
            mins,
            maxs,
            tracemask,
        },
        exclude,
    )
}

fn sweep_hull(
    world: &World,
    start: Vec3,
    end: Vec3,
    half: Vec3,
    exclude: Option<crate::AuthorityModelOwner>,
) -> clipmap_iw4::trace::Trace {
    sweep(
        world,
        start,
        end,
        (-half).to_array(),
        half.to_array(),
        crate::bullet_collision::MASK_PHYS_WORLD,
        exclude,
    )
}

fn alive(world: &World, client: u32) -> bool {
    world
        .client_meta(crate::ClientId(client))
        .is_some_and(|meta| meta.lifecycle == crate::ClientLifecycle::Alive)
}

fn pilot_of(world: &World, vehicle: u64) -> Option<u32> {
    world
        .round_script
        .players
        .iter()
        .find(|(_, slot)| {
            slot.piloting
                .as_ref()
                .is_some_and(|pilot| pilot.vehicle == vehicle)
        })
        .map(|(client, _)| *client)
}

pub(crate) fn aircraft_of(world: &World, client: crate::ClientId) -> Option<crate::ScriptModelId> {
    let script = &world.round_script;
    let pilot = script.players.get(&client.0)?.piloting.as_ref()?;
    script.entities.get(&pilot.vehicle)?.presence
}

fn mission_ride(world: &mut World, link: &PlayerLink) -> Option<u64> {
    let mut at = link.parent;
    for _ in 0..RIDE_LINKS {
        if !world.round_script.live(&at) {
            return None;
        }
        let scripted = world
            .round_script
            .vehicles
            .get(&at)
            .is_some_and(|heli| heli.flight.is_none());
        if scripted
            && let Value::String(model) = players::entity_field(world, at, "model")
            && helicopter_rank(&model).is_some()
        {
            return Some(at);
        }
        at = world
            .round_script
            .entities
            .get(&at)?
            .linked_to
            .as_ref()?
            .parent;
    }
    None
}

fn seated_on(world: &mut World, client: u32) -> Option<u64> {
    let link = world.round_script.players.get(&client)?.link.clone()?;
    mission_ride(world, &link)
}

pub(crate) fn reserved_ride_bounds(world: &mut World) -> Vec<(u32, [f32; 3], [f32; 3])> {
    let seats: Vec<_> = world
        .round_script
        .players
        .iter()
        .filter_map(|(client, slot)| Some((*client, slot.piloting.as_ref()?.seat.clone()?)))
        .collect();
    seats
        .into_iter()
        .filter_map(|(client, seat)| {
            let ride = mission_ride(world, &seat)?;
            let (mins, maxs) = physics::world_box(world, ride).ok()?;
            Some((client, mins, maxs))
        })
        .collect()
}

pub(crate) fn reserve_seat(world: &mut World, client: u32, link: PlayerLink) -> Option<PlayerLink> {
    let flying = world
        .round_script
        .players
        .get(&client)
        .is_some_and(|slot| slot.piloting.is_some());
    if !flying {
        return Some(link);
    }
    let slot = world.round_script.players.get_mut(&client)?;
    slot.piloting.as_mut()?.seat = Some(link);
    None
}

pub(crate) fn give_up_seat(world: &mut World, client: u32) -> bool {
    let Some(slot) = world.round_script.players.get_mut(&client) else {
        return false;
    };
    match &mut slot.piloting {
        Some(pilot) if in_cockpit(&slot.link, pilot) => {
            pilot.seat = None;
            true
        }
        _ => false,
    }
}

fn in_cockpit(link: &Option<PlayerLink>, pilot: &Pilot) -> bool {
    link.as_ref()
        .is_some_and(|link| link.parent == pilot.vehicle)
}

pub(crate) fn mission_link(slot: &mut PlayerSlot) -> Option<&mut PlayerLink> {
    match &mut slot.piloting {
        Some(pilot) if in_cockpit(&slot.link, pilot) => pilot.seat.as_mut(),
        _ => slot.link.as_mut(),
    }
}

pub(crate) fn mission_ground(slot: &mut PlayerSlot) -> Option<&mut GroundReference> {
    slot.piloting.as_mut().map(|pilot| &mut pilot.ground)
}

pub(crate) fn set_mission_controls(
    world: &mut World,
    id: crate::ClientId,
    set: impl FnOnce(&mut ScriptControls),
) {
    let mut controls = world.client_meta_mut(id).controls;
    let pilot = world
        .round_script
        .players
        .get_mut(&id.0)
        .and_then(|slot| slot.piloting.as_mut());
    if let Some(pilot) = pilot {
        pilot.show_to_mission(&mut controls);
        set(&mut controls);
        pilot.hide_from_mission(&mut controls);
    } else {
        set(&mut controls);
    }
    world.client_meta_mut(id).controls = controls;
}

fn resume_seat(
    world: &mut World,
    client: u32,
    mut ground: GroundReference,
    seat: Option<PlayerLink>,
) -> bool {
    if let Some(entity) = ground.entity.filter(|id| world.round_script.live(id)) {
        ground.axis = math_iw4::angles_to_axis(pose(world, entity).1);
    }
    let reference = ground.axis;
    if let Some(slot) = world.round_script.players.get_mut(&client) {
        slot.ground_reference = ground;
    }
    let Some(seat) =
        seat.filter(|seat| alive(world, client) && world.round_script.live(&seat.parent))
    else {
        return false;
    };
    let Ok((_, axis)) = players::link_parent_pose(world, seat.parent, seat.tag.as_deref()) else {
        return false;
    };
    links::write_view(world, client, math_iw4::axis_to_angles(axis));
    players::link_player(
        world,
        client,
        PlayerLink {
            parent_axis: links::relative(axis, reference),
            blend: None,
            ..seat
        },
    );
    true
}

pub(crate) fn toggle(world: &mut World, client: u32, requested: &str) -> bool {
    if let Some(pilot) = world
        .round_script
        .players
        .get(&client)
        .and_then(|slot| slot.piloting.clone())
    {
        if damage::disabled(world, pilot.vehicle) {
            return false;
        }
        let seated = pilot
            .seat
            .is_some_and(|seat| world.round_script.live(&seat.parent));
        let ground = exit_spot(world, pilot.vehicle, REMOVE_DROP).or(pilot.boarded_from);
        if ground.is_none() && !seated {
            tell(world, client, "No ground below; fly over land first");
            return false;
        }
        release(world, client, ground);
        remove(world, pilot.vehicle);
        return true;
    }
    match spawn(world, client, requested) {
        Ok(()) => true,
        Err(error) => {
            diag::warn!(Sim, "littlebird: client={client} {error}");
            tell(world, client, &format!("littlebird: {error}"));
            false
        }
    }
}

fn spawn(world: &mut World, client: u32, requested: &str) -> Result<(), String> {
    can_board(world, client)?;
    let model = world.flyable_model(requested)?;
    let kind = helicopter_rank(&model).map(|rank| HELICOPTER_NAMES[rank]);
    let definition = world
        .vehicle_definitions()
        .find(|name| {
            (kind == Some(GUNSHIP) && *name == GUNSHIP_DEFINITION)
                || (model.eq_ignore_ascii_case(BLACK_HAWK) && *name == "blackhawk_minigun")
        })
        .or_else(|| {
            world
                .vehicle_definitions()
                .find(|name| kind.is_some_and(|kind| squash(name).contains(kind)))
        })
        .map(str::to_owned);
    let ps = *world
        .player(crate::ClientId(client))
        .ok_or("player has not spawned")?;
    let velocity = seated_on(world, client)
        .and_then(|ride| world.round_script.vehicles.get(&ride))
        .map_or([0.0; 3], |ride| ride.velocity);
    let angles = [0.0, ps.viewangles[1], 0.0];
    let vehicle = spawn_vehicle(
        world,
        "script_vehicle",
        ps.origin,
        angles,
        &model,
        Some(Heli {
            owner: Some(client),
            velocity,
            def_accel: match kind {
                Some(GUNSHIP) => world
                    .vehicle_accel(GUNSHIP_DEFINITION)
                    .filter(|a| a.is_finite() && *a > 0.0)
                    .unwrap_or(20.0 * MPH),
                Some("blackhawk") => definition
                    .as_deref()
                    .and_then(|name| world.vehicle_accel(name))
                    .filter(|a| a.is_finite() && *a > 0.0)
                    .unwrap_or(15.0 * MPH),
                _ => 0.0,
            },
            engine: definition
                .as_deref()
                .and_then(|name| world.vehicle_engine(name))
                .cloned()
                .map(engine::Engine::new),
            flight: Some(Airframe {
                ceiling: ps.origin[2] + CEILING,
                grounded: false,
                view: View::Chase,
                eye: None,
                turret: None,
                guns: [None; 2],
                trigger: false,
                racks: missiles::Racks::default(),
                craft: None,
                trail: Vec3::ZERO,
                crew: ropes::Crew::default(),
                armor: None,
            }),
            ..Heli::default()
        }),
    )?;
    let Value::Object(id) = vehicle else {
        return Err("helicopter allocation did not return an entity".into());
    };
    let placed = place(world, id, client, Vec3::from_array(ps.origin));
    if let Err(error) = placed {
        world.round_script.delete_entity(id);
        return Err(error);
    }
    let rotor = kind.and_then(|kind| world.rotor_clip(kind));
    let size = physics::bounds(world, id)?.1;
    let frame = match equip(world, id, &model) {
        Ok(frame) => frame,
        Err(message) => {
            remove(world, id);
            return Err(message);
        }
    };
    let armor = damage::install(world, id, frame.craft);
    airframe_mut(world, id).unwrap().armor = armor;
    let entity = world.round_script.entities.get_mut(&id).unwrap();
    entity.can_damage = armor.is_some();
    entity.anim_op = rotor.map(|clip| Some(clip.as_str().into()));
    diag::info!(
        Sim,
        "littlebird: client={client} model={model} definition={definition:?} half={size:.0} rotor={} eye={:?} guns={} rockets={} turret={}",
        entity.anim_op.is_some(),
        frame.eye,
        frame.guns.iter().flatten().count(),
        frame.racks.loaded(),
        frame.turret.is_some()
    );
    if frame.door_gun()
        && let Err(error) = ropes::embark(world, id)
    {
        diag::info!(Sim, "ropes: the cabin stays empty: {error}");
    }
    board(world, client, id)?;
    for parked in parked(world) {
        if parked != id
            && !damage::disabled(world, parked)
            && world.round_script.vehicles[&parked].owner == Some(client)
            && pilot_of(world, parked).is_none()
        {
            remove(world, parked);
        }
    }
    Ok(())
}

fn airframe(world: &World, id: u64) -> Option<Airframe> {
    world.round_script.vehicles.get(&id)?.flight
}

fn airframe_mut(world: &mut World, id: u64) -> Option<&mut Airframe> {
    world.round_script.vehicles.get_mut(&id)?.flight.as_mut()
}

fn remove(world: &mut World, id: u64) {
    ropes::disembark(world, id);
    for gun in airframe(world, id)
        .into_iter()
        .flat_map(|frame| frame.guns)
        .flatten()
    {
        world.round_script.delete_entity(gun);
    }
    world.round_script.delete_entity(id);
}

fn equip(world: &mut World, id: u64, model: &str) -> Result<Airframe, String> {
    let (origin, angles) = pose(world, id);
    let axis = math_iw4::angles_to_axis(angles).map(Vec3::from_array);
    let local = |at: [f32; 3]| {
        let offset = Vec3::from_array(at) - origin;
        Vec3::from_array(axis.map(|axis| axis.dot(offset)))
    };
    let rank = helicopter_rank(model);
    let gunship = rank.is_some_and(|rank| HELICOPTER_NAMES[rank] == GUNSHIP);
    let door = model.eq_ignore_ascii_case(BLACK_HAWK);
    let from_seat = match rank {
        _ if door => Some(Vec3::new(-5.0, 0.0, 31.0)),
        Some(0) => Some(EYE_FROM_SEAT),
        Some(_) if gunship => Some(GUNSHIP_EYE_FROM_SEAT),
        _ => None,
    };
    let eye = from_seat.and_then(|from_seat| {
        PILOT_TAGS
            .into_iter()
            .find_map(|tag| presence::tag_world(world, id, tag))
            .map(|(at, _)| local(at) + from_seat)
    });
    let turret = (gunship || door)
        .then(|| gunner::mount(world, id, local, door))
        .flatten();
    if door && (eye.is_none() || turret.is_none()) {
        return Err("Black Hawk cockpit or side minigun unavailable".into());
    }
    let gun = GUN_WEAPONS
        .into_iter()
        .filter(|_| !gunship && !door)
        .find(|name| crate::script_player::weapon_named(world, name).is_ok());
    let guns = GUN_MOUNTS.map(|(tag, model)| {
        turrets::mount(world, id, tag, gun?, model)
            .inspect_err(|error| diag::warn!(Sim, "littlebird: no gun on {tag}: {error}"))
            .ok()
    });
    let racks = if turret.is_some() || guns.iter().any(Option::is_some) {
        let kinds: &'static [missiles::Kind] = if gunship {
            &missiles::GUNSHIP
        } else if door {
            &missiles::BLACK_HAWK
        } else {
            &missiles::LITTLE_BIRD
        };
        missiles::load(world, id, kinds)
    } else {
        missiles::Racks::default()
    };
    let frame = airframe_mut(world, id).ok_or("vehicle has no flight model")?;
    frame.eye = eye;
    frame.turret = turret;
    frame.guns = guns;
    frame.racks = racks;
    frame.craft = match rank {
        Some(0) => Some(feel::Craft::LittleBird),
        _ if gunship => Some(feel::Craft::Apache),
        _ if door => Some(feel::Craft::BlackHawk),
        _ => None,
    };
    Ok(*frame)
}

fn parked(world: &World) -> Vec<u64> {
    world
        .round_script
        .vehicles
        .iter()
        .filter(|(id, heli)| heli.flight.is_some() && world.round_script.live(id))
        .map(|(id, _)| *id)
        .collect()
}

fn exit_distance(half: Vec3) -> f32 {
    (half.y * BODY_SHARE_OF_SPAN + EXIT_CLEARANCE).max(EXIT_DISTANCE)
}

fn seat(world: &mut World, id: u64) -> Result<Vec3, String> {
    let (center, _) = physics::bounds(world, id)?;
    let (origin, angles) = pose(world, id);
    Ok(origin + rotated(center, angles) - Vec3::Z * SEAT_BELOW_CENTER)
}

fn place(world: &mut World, id: u64, client: u32, feet: Vec3) -> Result<(), String> {
    let (center, half) = hull(world, id)?;
    let angles = pose(world, id).1;
    let offset = rotated(center, angles);
    let exclude = owner(world, id);
    let (lowest, steps) = if seated_on(world, client).is_some() {
        (SEATED_SPAWN_HEIGHT, SEATED_SPAWN_STEPS)
    } else {
        (SPAWN_HEIGHT, 1)
    };
    let at = (0..steps)
        .map(|step| feet + Vec3::Z * (half.z + lowest + step as f32 * SEATED_SPAWN_STEP))
        .find(|at| sweep_hull(world, *at, *at, half, exclude).startsolid == 0)
        .ok_or("no room above you; move to a clear area")?;
    world
        .round_script
        .set_object_field(id, "origin", Value::Vector((at - offset).to_array()));
    Ok(())
}

fn rotated(v: Vec3, angles: [f32; 3]) -> Vec3 {
    let axis = math_iw4::angles_to_axis([0.0, angles[1], 0.0]).map(Vec3::from_array);
    axis[0] * v.x + axis[1] * v.y + axis[2] * v.z
}

fn can_board(world: &mut World, client: u32) -> Result<(), String> {
    if !alive(world, client) {
        return Err("you must be alive".into());
    }
    let slot = world
        .round_script
        .players
        .get(&client)
        .ok_or("player has disconnected")?;
    let walking = world
        .player(crate::ClientId(client))
        .is_some_and(|ps| ps.pm_type == 0);
    if slot.link.is_none() && !walking {
        return Err("noclip or the mission is moving you right now".into());
    }
    Ok(())
}

fn board(world: &mut World, client: u32, vehicle: u64) -> Result<(), String> {
    can_board(world, client)?;
    let (center, _) = physics::bounds(world, vehicle)?;
    let id = crate::ClientId(client);
    let mut controls = world
        .client_meta(id)
        .ok_or("player has disconnected")?
        .controls;
    let ps = *world.player(id).ok_or("player has not spawned")?;
    let slot = world.round_script.players.get_mut(&client).unwrap();
    let ground = std::mem::take(&mut slot.ground_reference);
    let seat = slot.link.take();
    let [pitch, yaw, _] = ps.viewangles;
    links::write_view(world, client, [pitch, yaw, 0.0]);
    let identity = math_iw4::angles_to_axis([0.0; 3]);
    players::link_player(
        world,
        client,
        PlayerLink {
            parent: vehicle,
            tag: None,
            origin: [center.x, center.y, center.z - SEAT_BELOW_CENTER],
            angles: [0.0; 3],
            use_offset: true,
            view: LinkView::Free,
            clamp: None,
            parent_axis: identity,
            view_fraction: 0.0,
            use_tag_angles: false,
            link_axis: identity,
            restore_view: None,
            blend: None,
            clamp_transition: None,
        },
    );
    if let Some(ps) = world.player_mut(id) {
        ps.link_flags |= playerstate_iw4::LINK_FLAGS_WEAPON_VIEW_ONLY;
    }
    let frame = airframe(world, vehicle);
    if let Some(frame) = &frame {
        feel::boarded(frame);
    }
    let damageable = frame.and_then(|frame| frame.armor).and_then(|_| {
        let object = world.round_script.players.get(&client)?.object;
        Some(std::mem::replace(
            &mut world.round_script.entities.get_mut(&object)?.can_damage,
            false,
        ))
    });
    let mut pilot = Pilot {
        damageable,
        vehicle,
        boarded_from: seat.is_none().then(|| Vec3::from_array(ps.origin)),
        seat,
        ground,
        weapons_disabled: false,
        usability_disabled: false,
        viewmodel_hidden: false,
        sights: frame.map_or([None; 2], |frame| missiles::sights(world, client, &frame)),
        panel: frame.and_then(|frame| panel::open(world, client, &frame)),
        scope: None,
        lased: Vec::new(),
    };
    controls.linked = true;
    pilot.hide_from_mission(&mut controls);
    world.client_meta_mut(id).controls = controls;
    let slot = world.round_script.players.get_mut(&client).unwrap();
    slot.pressed_buttons = 0;
    slot.piloting = Some(pilot);
    show_body(world, client, false);
    let inside = frame.is_some_and(|frame| frame.view == View::Cockpit);
    show_crew(world, vehicle, !inside);
    tell(
        world,
        client,
        "Move: fly   Look: turn   Jump: climb   Crouch: descend   Sprint: faster",
    );
    let guns = frame.is_some_and(|frame| frame.guns.iter().any(Option::is_some));
    let rockets = frame.is_some_and(|frame| frame.racks.loaded());
    let switchable = frame.is_some_and(|frame| frame.racks.switchable());
    if frame.is_some_and(|frame| frame.door_gun()) {
        let soldiers = frame.is_some_and(|frame| frame.crew.aboard() > 0);
        let help: String = [
            (rockets, "Aim: missiles   "),
            (switchable, "Switch weapon: rockets or Hellfires   "),
            (true, "Melee: chase / cockpit / side gun   "),
            (soldiers, "Frag grenade: ropes out   "),
            (true, "Use: get out from chase or cockpit"),
        ]
        .into_iter()
        .filter_map(|(shown, text)| shown.then_some(text))
        .collect();
        tell(world, client, &help);
        return Ok(());
    }
    let gunner = frame.is_some_and(|frame| frame.turret.is_some());
    let cockpit = !gunner && frame.is_some_and(|frame| frame.eye.is_some());
    let help: String = [
        (guns, "Fire: miniguns   "),
        (gunner, "Fire: chain gun   "),
        (rockets, "Aim: missiles   "),
        (switchable, "Switch weapon: rockets or Hellfires   "),
        (gunner, "Melee: change view   "),
        (cockpit, "Melee: cockpit view   "),
        (true, "Use: get out"),
    ]
    .into_iter()
    .filter_map(|(shown, text)| shown.then_some(text))
    .collect();
    tell(world, client, &help);
    Ok(())
}

fn switch_view(world: &mut World, client: u32, vehicle: u64) {
    let Some(frame) = airframe_mut(world, vehicle) else {
        return;
    };
    let next = frame.next_view();
    let left = std::mem::replace(&mut frame.view, next);
    let gunning = frame.gunning();
    show_crew(world, vehicle, next != View::Cockpit);
    if next == View::Door || left == View::Door {
        let yaw = pose(world, vehicle).1[1];
        let entering = next == View::Door;
        links::write_view(
            world,
            client,
            if entering {
                [0.0, yaw + crate::door_gun::REST_YAW, 0.0]
            } else {
                [0.0, yaw, 0.0]
            },
        );
        let outside = airframe(world, vehicle).is_some_and(|frame| frame.aims_outside());
        let sights = world.round_script.players[&client]
            .piloting
            .as_ref()
            .map_or([None; 2], |pilot| pilot.sights);
        for (sight, shown) in sights.into_iter().zip([entering || outside, !entering]) {
            if let Some(sight) = sight {
                let _ = missiles::show_reticle(world, sight, shown);
            }
        }
        if entering {
            tell(
                world,
                client,
                if world.round_script.profile == asset_core::RuntimeProfile::Campaign {
                    "Side gun   Fire shoots   Aim spins   Q/E turn   F deploys soldiers   H joins them   V returns"
                } else {
                    "Side gun   Fire shoots   Aim spins   WASD flies   Q/E turn   H ropes down   V returns"
                },
            );
        }
        return;
    }
    if left != View::Gunner && !gunning {
        return;
    }
    let scope = if gunning {
        gunner::enter(world, client)
    } else {
        None
    };
    let Some(pilot) = world
        .round_script
        .players
        .get_mut(&client)
        .and_then(|slot| slot.piloting.as_mut())
    else {
        return;
    };
    let scope = std::mem::replace(&mut pilot.scope, scope);
    let reticle = pilot.sights[0];
    if let Some(scope) = scope {
        gunner::leave(world, client, scope);
    }
    if let Some(reticle) = reticle
        && let Err(error) = missiles::show_reticle(world, reticle, !gunning)
    {
        diag::warn!(Sim, "{GUNSHIP}: the reticle stays as it was: {error}");
    }
}

fn show_crew(world: &mut World, vehicle: u64, shown: bool) {
    let door = airframe(world, vehicle).is_some_and(|frame| frame.door_gun());
    if airframe(world, vehicle).is_none_or(|frame| frame.turret.is_none()) {
        return;
    }
    presence::settle_collision(world);
    let presence = world
        .round_script
        .entities
        .get(&vehicle)
        .and_then(|entity| entity.presence);
    let Some(dobj) = presence
        .and_then(|presence| world.collision_owner_mut(presence))
        .and_then(|row| row.dobj.as_mut())
    else {
        return;
    };
    let pilot = PartSelection::One {
        tag: if door {
            "front_door_l_jnt"
        } else {
            GUNSHIP_PILOT
        },
        model: None,
    };
    if let Err(error) = dobj.set_parts_hidden(pilot, !shown) {
        diag::warn!(Sim, "{GUNSHIP}: the pilot stays in view: {error}");
    }
}

fn show_body(world: &mut World, client: u32, shown: bool) {
    let runtime = &mut world.round_script;
    let Some(object) = runtime.players.get(&client).map(|slot| slot.object) else {
        return;
    };
    let (Some(entity), Some(bit)) = (runtime.entities.get_mut(&object), 1u64.checked_shl(client))
    else {
        return;
    };
    if shown {
        entity.hidden_from &= !bit;
    } else {
        entity.hidden_from |= bit;
    }
}

fn release(world: &mut World, client: u32, spot: Option<Vec3>) {
    let Some(mut pilot) = world
        .round_script
        .players
        .get_mut(&client)
        .and_then(|slot| slot.piloting.take())
    else {
        return;
    };
    let id = crate::ClientId(client);
    ropes::cancel_rider(world, pilot.vehicle);
    if let Some(previous) = pilot.damageable
        && let Some(slot) = world.round_script.players.get(&client)
        && let Some(entity) = world.round_script.entities.get_mut(&slot.object)
    {
        entity.can_damage = previous;
        damage::shield(world, pilot.vehicle, None);
    }
    let panel = pilot.panel.into_iter().flat_map(panel::Panel::elements);
    for element in pilot.sights.into_iter().flatten().chain(panel) {
        hud::destroy(world, element);
    }
    if let Some(scope) = pilot.scope.take() {
        gunner::leave(world, client, scope);
        if let Some(frame) = airframe_mut(world, pilot.vehicle) {
            frame.view = View::Chase;
        }
    }
    if let Some(frame) = airframe_mut(world, pilot.vehicle)
        && frame.door_gun()
    {
        frame.view = View::Chase;
    }
    let flown = world
        .round_script
        .players
        .get(&client)
        .is_some_and(|slot| slot.link.is_none() || in_cockpit(&slot.link, &pilot));
    if flown {
        players::unlink_player(world, client);
    }
    if world.client_meta(id).is_some() {
        pilot.show_to_mission(&mut world.client_meta_mut(id).controls);
    }
    show_body(world, client, true);
    show_crew(world, pilot.vehicle, true);
    let seat = pilot.seat.filter(|_| flown);
    let seated = resume_seat(world, client, pilot.ground, seat);
    let tick = world.step_request.as_ref().expect("step_request").tick;
    world.push_entity_event(
        tick,
        crate::EventAudience::Client(id),
        entity_iw4::EntityEventKind::RESET_ADS,
        crate::EntityEventPayload {
            number: client as i32,
            ..Default::default()
        },
    );
    if let Some(spot) = spot.filter(|_| !seated) {
        world.set_origin(id, spot.to_array());
    }
}

fn exit_spot(world: &mut World, vehicle: u64, drop: f32) -> Option<Vec3> {
    let middle = seat(world, vehicle).ok()?;
    let half = physics::bounds(world, vehicle).ok()?.1;
    let reach = exit_distance(half);
    let angles = pose(world, vehicle).1;
    let exclude = owner(world, vehicle);
    let usual = [90.0, -90.0, 180.0, 0.0]
        .into_iter()
        .map(|turn| (middle, reach, turn));
    let rescue = damage::disabled(world, vehicle);
    let extra = (0..if rescue { 24 } else { 0 }).map(|i| {
        (
            middle + Vec3::Z * SEAT_BELOW_CENTER,
            reach + 96.0 * (i / 12) as f32,
            30.0 * (i % 12) as f32,
        )
    });
    usual.chain(extra).find_map(|(middle, reach, turn)| {
        let forward = math_iw4::angle_vectors([0.0, angles[1] + turn, 0.0]).0;
        let side = middle + Vec3::from_array(forward) * reach;
        let step = |start, end| {
            sweep(
                world,
                start,
                end,
                PLAYER_MINS,
                PLAYER_MAXS,
                MASK_PLAYER_SOLID,
                exclude,
            )
        };
        let out = step(middle, side);
        if !rescue && (out.startsolid != 0 || out.fraction < 1.0) {
            return None;
        }
        let down = side - Vec3::Z * (half.z + drop);
        let floor = step(side, down);
        (floor.startsolid == 0 && floor.fraction < 1.0 && floor.normal[2] >= 0.7)
            .then(|| side + (down - side) * floor.fraction + Vec3::Z * 0.125)
    })
}

pub(super) fn seat_players(world: &mut World) {
    let rows: Vec<_> = world
        .round_script
        .players
        .iter_mut()
        .map(|(client, slot)| {
            let pressed = std::mem::take(&mut slot.pressed_buttons);
            (*client, slot.piloting.clone(), pressed)
        })
        .collect();
    for (client, piloting, pressed) in rows {
        let used = pressed & USE != 0;
        let Some(pilot) = piloting else {
            if used {
                board_nearby(world, client);
            }
            continue;
        };
        let linked = world
            .round_script
            .players
            .get(&client)
            .and_then(|slot| slot.link.as_ref())
            .is_some_and(|link| link.parent == pilot.vehicle);
        if !linked || !alive(world, client) || !world.round_script.live(&pilot.vehicle) {
            release(world, client, None);
        } else if damage::disabled(world, pilot.vehicle)
            || airframe(world, pilot.vehicle).is_some_and(|frame| frame.crew.rappelling())
        {
            continue;
        } else if pressed & buttons::FASTROPE != 0 {
            ropes::order(world, client, pilot.vehicle, true);
        } else if pressed & SWITCH_VIEW != 0 {
            switch_view(world, client, pilot.vehicle);
        } else if pressed & ropes::ORDER != 0 {
            ropes::order(world, client, pilot.vehicle, false);
        } else if used && pilot.scope.is_some() {
            gunner::swap_polarity(world, client);
        } else if used
            && !airframe(world, pilot.vehicle).is_some_and(|frame| frame.view == View::Door)
        {
            match exit_spot(world, pilot.vehicle, EXIT_DROP) {
                Some(spot) => release(world, client, Some(spot)),
                None => tell(world, client, "Land in the open to get out"),
            }
        }
    }
}

fn board_nearby(world: &mut World, client: u32) {
    let usable = world
        .client_meta(crate::ClientId(client))
        .is_some_and(|meta| !meta.controls.usability_disabled && !meta.controls.frozen);
    let Some(at) = world
        .player(crate::ClientId(client))
        .filter(|_| usable)
        .map(|ps| Vec3::from_array(ps.origin))
    else {
        return;
    };
    let mut nearest: Option<(f32, u64)> = None;
    for id in parked(world) {
        if damage::disabled(world, id) {
            continue;
        }
        let (Ok(seat), Ok((_, half))) = (seat(world, id), physics::bounds(world, id)) else {
            continue;
        };
        let gap = seat - at;
        let distance = gap.truncate().length();
        if distance <= exit_distance(half) + BOARD_MARGIN
            && gap.z.abs() <= half.z + EXIT_DROP
            && nearest.is_none_or(|(best, _)| distance < best)
            && pilot_of(world, id).is_none()
        {
            nearest = Some((distance, id));
        }
    }
    if let Some((_, vehicle)) = nearest {
        let _ = board(world, client, vehicle);
    }
}

fn stick(world: &World, vehicle: u64) -> Option<Stick> {
    let client = pilot_of(world, vehicle)?;
    let id = crate::ClientId(client);
    let [pitch, yaw, _] = world.player(id)?.viewangles;
    if world.client_meta(id)?.controls.frozen {
        return Some(Stick::default());
    }
    let frame = airframe(world, vehicle)?;
    let gunning = frame.gunning() || frame.view == View::Door;
    let slot = world.round_script.players.get(&client)?;
    let held = |mask: u32| slot.held_buttons & mask != 0;
    let axis = |value: i8| (f32::from(value) / 127.0).clamp(-1.0, 1.0);
    Some(Stick {
        forward: axis(slot.movement_input[0]),
        right: axis(slot.movement_input[1]),
        climb: f32::from(u8::from(held(buttons::JUMP)))
            - f32::from(u8::from(held(buttons::CROUCH | buttons::PRONE))),
        boost: held(buttons::SPRINT),
        slow: gunning && held(buttons::ADS),
        course: yaw,
        yaw_input: f32::from(u8::from(held(buttons::CHANGE_ZOOM))) - f32::from(u8::from(held(USE))),
        yaw: (!gunning).then_some(yaw),
        nose_down: if gunning { 0.0 } else { aim_tilt(pitch) },
    })
}

fn player_below(world: &World, center: Vec3, half: Vec3) -> bool {
    let reach = half.truncate().length() + LANDING_MARGIN;
    world.round_script.players.keys().any(|client| {
        let Some(ps) = world.player(crate::ClientId(*client)) else {
            return false;
        };
        let gap = center - Vec3::from_array(ps.origin);
        alive(world, *client) && gap.z > half.z && gap.truncate().length() < reach
    })
}

fn steer(velocity: Vec3, stick: Option<Stick>, thrust: f32) -> (Vec3, feel::Push) {
    let (hold, planar, climb) = match stick {
        Some(stick) => {
            let (forward, right, _) = math_iw4::angle_vectors([0.0, stick.course, 0.0]);
            let speed = if stick.boost {
                BOOST_SPEED
            } else {
                CRUISE_SPEED
            };
            let wanted = (Vec3::from_array(forward) * stick.forward
                + Vec3::from_array(right) * stick.right)
                .clamp_length_max(1.0);
            (wanted, wanted * speed, stick.climb * CLIMB_SPEED)
        }
        None => (Vec3::ZERO, Vec3::ZERO, -UNPILOTED_SINK),
    };
    let level = velocity.with_z(0.0);
    let most = ACCEL * thrust * TICK_S;
    let change = (planar - level).clamp_length_max(most);
    let step = CLIMB_ACCEL * TICK_S;
    let climbing = velocity.z + (climb - velocity.z).clamp(-step, step);
    let push = feel::Push {
        hold,
        pull: change / most,
        pace: (level.length() / CRUISE_SPEED).min(1.0),
    };
    ((level + change).with_z(climbing), push)
}

fn turn(angle: &mut f32, speed: &mut f32, target: f32, limits: [f32; 3]) {
    let [max_speed, accel, decel] = limits;
    let left = math_iw4::angle_subtract(target, *angle);
    let half_step = TICK_S * 0.5;
    let braking = decel * ((half_step * half_step + 2.0 * left.abs() / decel).sqrt() - half_step);
    let wanted = max_speed
        .min(braking)
        .min(left.abs() / TICK_S)
        .copysign(left);
    let change = wanted - *speed;
    let step = if *speed * change < 0.0 { decel } else { accel } * TICK_S;
    *speed += change.clamp(-step, step);
    *angle = math_iw4::angle_subtract(*angle + *speed * TICK_S, 0.0);
}

fn tilt(velocity: Vec3, yaw: f32) -> [f32; 2] {
    let (forward, right, _) = math_iw4::angle_vectors([0.0, yaw, 0.0]);
    let lean = |axis: [f32; 3]| {
        (velocity.dot(Vec3::from_array(axis)) / CRUISE_SPEED).clamp(-1.0, 1.0) * MAX_TILT
    };
    [lean(forward), lean(right)]
}

fn aim_tilt(pitch: f32) -> f32 {
    let down = math_iw4::angle_subtract(pitch, 0.0);
    ((down - AIM_TILT_START) * AIM_TILT_CATCH_UP)
        .min(down)
        .clamp(0.0, MAX_AIM_TILT)
}

pub(super) fn advance(world: &mut World, id: u64) -> Result<physics::Motion, String> {
    if let Some(motion) = damage::fall(world, id) {
        return Ok(motion);
    }
    let (center, half) = hull(world, id)?;
    let (origin, mut angles) = pose(world, id);
    let exclude = owner(world, id);
    let mut stick = stick(world, id);
    let heli = &world.round_script.vehicles[&id];
    let mut frame = heli.flight.ok_or("vehicle has no flight model")?;
    let mut angular = heli.angle_vel;
    let mut velocity = Vec3::from_array(heli.velocity);
    if frame.crew.holds_still() {
        stick = Some(Stick {
            yaw: stick.and_then(|stick| stick.yaw).map(|_| angles[1]),
            climb: frame.crew.lift,
            ..Stick::default()
        });
    }
    let start = origin + rotated(center, angles);
    if stick.is_none() && player_below(world, start, half) {
        stick = Some(Stick::default());
    }
    let feel = feel::of(&frame);
    let seconds = players::now_ms(world) as f32 / 1000.0;

    let stock = stick.is_some()
        && feel.is_some_and(|feel| matches!(feel.mode, feel::Mode::Stock))
        && matches!(
            frame.craft,
            Some(feel::Craft::Apache | feel::Craft::BlackHawk)
        );
    let before = (angles, angular);
    let (steered, push) = if let Some(input) = stick.filter(|_| stock) {
        match frame.craft {
            Some(feel::Craft::Apache) => stock::fly(
                world,
                id,
                input,
                &mut angles,
                &mut angular,
                &stock::APACHE,
                stock::Steering::Aim,
            ),
            Some(feel::Craft::BlackHawk) if frame.view == View::Door => stock::fly(
                world,
                id,
                input,
                &mut angles,
                &mut angular,
                &stock::BLACK_HAWK_DOOR,
                stock::Steering::Door,
            ),
            _ => stock::fly(
                world,
                id,
                input,
                &mut angles,
                &mut angular,
                &stock::BLACK_HAWK,
                stock::Steering::Aim,
            ),
        }
    } else {
        if frame.view == View::Door {
            let old = angles[1];
            let wanted = stick.map_or(0.0, |s| s.yaw_input) * 65.0;
            let step = YAW_LIMITS[1] * TICK_S;
            angular[1] += (wanted - angular[1]).clamp(-step, step);
            angles[1] = math_iw4::angle_subtract(old + angular[1] * TICK_S, 0.0);
            if let Some(stick) = &mut stick {
                stick.course = angles[1];
            }
        } else if let Some(yaw) = stick.and_then(|stick| stick.yaw) {
            match feel {
                Some(feel) => feel.swing_yaw(&mut angles[1], &mut angular[1], yaw),
                None => turn(&mut angles[1], &mut angular[1], yaw, YAW_LIMITS),
            }
            if let Some(stick) = &mut stick {
                stick.course = angles[1];
            }
        } else {
            angular[1] = 0.0;
        }
        let thrust = feel.map_or(1.0, |feel| feel.thrust);
        steer(velocity, stick, thrust)
    };
    velocity = steered;
    let custom = feel.filter(|_| !stock);
    if !stock && matches!(frame.craft, Some(feel::Craft::BlackHawk)) {
        world.round_script.vehicles.get_mut(&id).unwrap().hover = None;
    }
    if start.z >= frame.ceiling {
        velocity.z = velocity.z.min(0.0);
    }

    let drift = custom
        .filter(|_| stick.is_some() && !frame.grounded)
        .map_or(Vec3::ZERO, |feel| feel.bob(seconds));
    let mut at = start;
    let mut left = TICK_S;
    frame.grounded = false;
    for _ in 0..4 {
        if left <= f32::EPSILON {
            break;
        }
        let end = at + (velocity + drift) * left;
        let trace = sweep_hull(world, at, end, half, exclude);
        if trace.startsolid != 0 {
            velocity = Vec3::ZERO;
            if stick.is_some_and(|stick| stick.climb > 0.0) {
                at.z += CLIMB_SPEED * left;
            }
            break;
        }
        at += (end - at) * trace.fraction;
        if trace.fraction >= 1.0 {
            break;
        }
        let normal = Vec3::from_array(trace.normal);
        velocity -= normal * velocity.dot(normal).min(0.0);
        at += normal * 0.125;
        if normal.z >= 0.7 {
            frame.grounded = true;
            velocity = velocity.with_z(velocity.z.max(0.0));
        }
        left *= 1.0 - trace.fraction;
    }

    let nose_down = stick.map_or(0.0, |stick| stick.nose_down);
    let aimed = if !frame.grounded && nose_down > 0.0 {
        let below = at - Vec3::Z * AIM_TILT_CLEARANCE;
        nose_down * sweep_hull(world, at, below, half, exclude).fraction
    } else {
        0.0
    };
    if frame.grounded {
        if stock {
            for i in [0, 2] {
                angles[i] = before.0[i];
                angular[i] = before.1[i];
            }
        }
        turn(&mut angles[0], &mut angular[0], 0.0, PITCH_LIMITS);
        turn(&mut angles[2], &mut angular[2], 0.0, ROLL_LIMITS);
    } else if stock {
        if aimed > 0.0 {
            (angles[0], angular[0]) = (before.0[0], before.1[0]);
            stock::aim(
                &world.round_script.vehicles[&id],
                steered,
                aimed,
                &mut angles,
                &mut angular,
            );
        }
    } else if let Some(feel) = custom {
        let lean = feel.lean(push, angles, angular[1]);
        let [nose, _, roll] = feel.sway(seconds, push.pace);
        let pitch = (lean[0] + aimed).min(lean[0].max(MAX_AIM_TILT));
        feel.swing_nose(&mut angles[0], &mut angular[0], pitch + nose);
        feel.swing_roll(&mut angles[2], &mut angular[2], lean[1] + roll);
    } else {
        let [pitch, roll] = tilt(velocity, angles[1]);
        turn(
            &mut angles[0],
            &mut angular[0],
            pitch.max(aimed),
            PITCH_LIMITS,
        );
        turn(&mut angles[2], &mut angular[2], roll, ROLL_LIMITS);
    }
    frame.trail = feel.map_or(Vec3::ZERO, |feel| feel.trail(frame.trail, push.pull));
    let next = at - rotated(center, angles);
    if !next.is_finite() || !velocity.is_finite() || !angles.into_iter().all(f32::is_finite) {
        return Err("helicopter flight produced non-finite motion".into());
    }
    let heli = world.round_script.vehicles.get_mut(&id).unwrap();
    heli.flight = Some(frame);
    heli.angle_vel = angular;
    heli.speed = velocity.length();
    heli.heading = math_iw4::angle_vectors([0.0, angles[1], 0.0]).0;
    Ok(physics::Motion {
        origin: next.to_array(),
        angles,
        velocity: velocity.to_array(),
        notes: Vec::new(),
    })
}

pub(super) fn handle_ropes(world: &mut World, id: u64) {
    if let Err(error) = ropes::advance(world, id) {
        diag::warn!(Sim, "ropes: {error}");
        ropes::disembark(world, id);
    }
}

pub(super) fn aim_camera(world: &mut World, id: u64) {
    damage::update(world, id);
    let Some(client) = pilot_of(world, id) else {
        return;
    };
    let Ok((center, half)) = physics::bounds(world, id) else {
        return;
    };
    let distance = CAMERA_DISTANCE + half.x * CAMERA_LENGTHS;
    let frame = airframe(world, id);
    if frame.is_some_and(|frame| frame.crew.on_rope()) {
        return;
    }
    let inside = frame.and_then(|frame| frame.camera());
    let gunning = frame.is_some_and(|frame| frame.gunning());
    let door = frame.is_some_and(|frame| frame.view == View::Door);
    let (origin, angles) = presence::drawn_pose(world, id).map_or_else(
        || pose(world, id),
        |(origin, angles)| (Vec3::from_array(origin), angles),
    );
    let number = world.round_script.entities[&id].number;
    let carrier_yaw = airframe_mut(world, id)
        .and_then(|frame| frame.turret.as_mut())
        .map(|gun| std::mem::replace(&mut gun.carrier_yaw, angles[1]));
    let feel = frame.and_then(|frame| feel::of(&frame));
    let roll = if gunning || door {
        0.0
    } else if inside.is_some() {
        angles[2]
    } else {
        feel.map_or(0.0, |feel| feel.chase_roll(angles[2]))
    };
    let seated = math_iw4::angles_to_axis(angles).map(Vec3::from_array);
    let focus = origin + rotated(center, angles) + Vec3::Z * half.z * CAMERA_HEIGHTS;
    let Some(view) = world
        .player(crate::ClientId(client))
        .map(|ps| ps.viewangles)
    else {
        return;
    };
    let view = match carrier_yaw.filter(|_| door) {
        Some(old) => {
            let turned = math_iw4::angle_subtract(angles[1], old);
            let view = crate::door_gun::limit([view[0], view[1] + turned, 0.0], angles[1]);
            links::write_view(world, client, view);
            view
        }
        None => view,
    };
    let pitch = math_iw4::angle_subtract(view[0], 0.0);
    let angles = [
        if gunning {
            pitch
        } else {
            pitch.clamp(-CAMERA_PITCH, CAMERA_PITCH)
        },
        view[1],
        roll,
    ];
    let trail = frame.map_or(Vec3::ZERO, |frame| frame.trail);
    let back = focus + trail - Vec3::from_array(math_iw4::angle_vectors(angles).0) * distance;
    let trace = sweep(
        world,
        focus,
        back,
        [-4.0; 3],
        [4.0; 3],
        crate::bullet_collision::MASK_PHYS_WORLD,
        owner(world, id),
    );
    let camera = match inside {
        Some(eye) => origin + seated[0] * eye.x + seated[1] * eye.y + seated[2] * eye.z,
        None => focus + (back - focus) * trace.fraction,
    };
    // The renderer hides the entity a linked view names.
    let entity_num = if gunning { number } else { client as i32 };
    let origin = camera.to_array();
    world
        .client_meta_mut(crate::ClientId(client))
        .linked_weapon_view = Some(if door {
        crate::LinkedWeaponView::at_door_gun(number, origin, angles)
    } else {
        crate::LinkedWeaponView {
            entity_num,
            origin,
            angles,
        }
    });
}

pub(super) fn operate_weapons(world: &mut World, id: u64) -> Result<(), String> {
    if damage::disabled(world, id) {
        damage::finish(world, id);
        return Ok(());
    }
    let Some(frame) = airframe(world, id) else {
        return Ok(());
    };
    if !frame.armed() {
        if let Some(client) = pilot_of(world, id) {
            panel::update(world, client, &frame, false);
        }
        return Ok(());
    }
    let nose = pose(world, id).1;
    let client = pilot_of(world, id);
    let pilot = client.map(crate::ClientId);
    let flash_hidden_from = pilot.filter(|_| frame.view != View::Chase);
    let held = client
        .filter(|_| {
            pilot
                .and_then(|pilot| world.client_meta(pilot))
                .is_some_and(|meta| !meta.controls.frozen)
        })
        .and_then(|client| world.round_script.players.get(&client))
        .map_or(0, |slot| slot.held_buttons);
    let target = client
        .and_then(|client| gunner_input(world, id, client))
        .map(|(point, _)| Vec3::from_array(point));
    let (held, launching) = match (frame.door_gun(), frame.view) {
        (true, View::Door) if frame.crew.rappelling() => (0, false),
        (true, View::Door) => (held, false),
        (true, _) => (0, held & FIRE_ROCKETS != 0),
        _ => (held, held & FIRE_ROCKETS != 0),
    };
    let trigger = held & FIRE_GUNS != 0;
    gunner::turn_barrels(world, id, held & (FIRE_GUNS | SPIN_BARRELS) != 0)?;
    gunner::operate(world, id, pilot, target, trigger)?;
    let mut firing = false;
    for gun in frame.guns.into_iter().flatten() {
        let aim = bore(turrets::muzzle(world, gun), target, nose);
        firing |= turrets::drive(world, gun, id, pilot, aim, trigger, flash_hidden_from)?;
    }
    let chain_gun = frame.turret.is_some_and(|gun| !gun.door) && !frame.gunning();
    if (firing || chain_gun && trigger)
        && let Some(feel) = feel::of(&frame)
    {
        feel.shake(world, pilot);
    }
    if let Some(entity) = world.round_script.entities.get_mut(&id) {
        entity.loop_sound = if trigger && frame.door_gun() {
            Some(gunner::FIRE_LOOP.into())
        } else {
            firing.then(|| GUN_FIRE_LOOP.into())
        };
    }
    if trigger != frame.trigger && frame.guns.iter().any(Option::is_some) {
        if let Some(frame) = airframe_mut(world, id) {
            frame.trigger = trigger;
        }
        let sound = if trigger { GUN_SPIN_UP } else { GUN_SPIN_DOWN };
        audio::waits::play(world, &Value::Object(id), &[Value::string(sound)], false)?;
    }
    missiles::operate(world, id, pilot, target, launching)?;
    if let (Some(client), Some(frame)) = (client, airframe(world, id)) {
        panel::update(world, client, &frame, trigger);
    }
    Ok(())
}

fn bore(from: [f32; 3], target: Option<Vec3>, nose: [f32; 3]) -> Vec3 {
    let wanted = target
        .and_then(|target| (target - Vec3::from_array(from)).try_normalize())
        .map_or(nose, |way| math_iw4::vect_to_angles(way.to_array()));
    let turn = math_iw4::angle_subtract(wanted[1], nose[1]).clamp(-FIRING_ARC, FIRING_ARC);
    Vec3::from_array(math_iw4::angle_vectors([wanted[0], nose[1] + turn, 0.0]).0)
}
