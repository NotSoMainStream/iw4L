use super::*;
use crate::weapon_panel::{APACHE_TUBES, LITTLE_BIRD_TUBES, MISSILES, PODS};

pub(crate) mod targeting;

const AIM_RANGE: f32 = 1000.0;
const RETICLE: (&str, i32) = (crate::REMOTE_SIGHT, 180);
const GUN_RETICLE: (&str, i32) = ("gfx/reticle/mg42_cross.tga", 64);
const LABEL_DROP: f32 = 76.0;

#[derive(Clone, Copy, Debug)]
enum Launchers {
    Tags([&'static str; 2]),
    Wings(Vec3),
}

#[derive(Debug)]
pub(super) struct Kind {
    weapons: &'static [&'static str],
    label: &'static str,
    launchers: Launchers,
    interval_ms: i32,
    guided: bool,
    rounds: u8,
    reload_ms: i32,
}

const RELOAD_PAUSE_MS: i32 = 1200;

pub(super) const LITTLE_BIRD: [Kind; 1] = [Kind {
    weapons: &["littlebird_ffar"],
    label: "Rockets",
    launchers: Launchers::Tags(["tag_missile_left", "tag_missile_right"]),
    interval_ms: 250,
    guided: false,
    rounds: PODS * LITTLE_BIRD_TUBES,
    reload_ms: 500,
}];

pub(super) const GUNSHIP: [Kind; 2] = [
    Kind {
        weapons: &["cobra_ffar_mp"],
        label: "Rockets",
        launchers: Launchers::Tags(["tag_flash_3", "tag_flash_22"]),
        interval_ms: 200,
        guided: false,
        rounds: PODS * APACHE_TUBES,
        reload_ms: 500,
    },
    Kind {
        weapons: &["apache_hellfire", "harrier_ffar_mp"],
        label: "Hellfire: laser guided",
        launchers: Launchers::Tags(["tag_flash_2", "tag_flash_11"]),
        interval_ms: 1000,
        guided: true,
        rounds: MISSILES,
        reload_ms: 1000,
    },
];

pub(super) const BLACK_HAWK: [Kind; 2] = {
    let [rockets, hellfires] = GUNSHIP;
    [
        Kind {
            launchers: Launchers::Wings(Vec3::new(74.0, 80.0, -88.0)),
            ..rockets
        },
        Kind {
            launchers: Launchers::Wings(Vec3::new(72.0, 110.0, -87.0)),
            ..hellfires
        },
    ]
};

impl Kind {
    fn launcher(
        &self,
        world: &mut World,
        id: u64,
        side: usize,
    ) -> Option<(Option<&'static str>, [f32; 3])> {
        match self.launchers {
            Launchers::Tags(tags) => {
                presence::tag_world(world, id, tags[side]).map(|(from, _)| (Some(tags[side]), from))
            }
            Launchers::Wings(at) => {
                let (origin, angles) = pose(world, id);
                let at = at.with_y([at.y, -at.y][side]);
                Some((None, (origin + rotated(at, angles)).to_array()))
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Rack {
    weapon: u32,
    kind: &'static Kind,
    left: u8,
    reload_at_ms: Option<i32>,
}

impl Rack {
    fn spend(&mut self, now: i32) {
        self.left -= 1;
        if self.left == 0 {
            self.reload_at_ms.get_or_insert(now + RELOAD_PAUSE_MS);
        }
    }

    fn reload(&mut self, now: i32) {
        if self.reload_at_ms.is_none_or(|at| now < at) {
            return;
        }
        self.left += 1;
        self.reload_at_ms = (self.left < self.kind.rounds).then_some(now + self.kind.reload_ms);
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Racks {
    racks: [Option<Rack>; 2],
    selected: usize,
    next_shot_ms: i32,
    tracking: Option<targeting::Marker>,
}

impl Racks {
    pub(super) fn loaded(&self) -> bool {
        self.racks.iter().any(Option::is_some)
    }

    pub(super) fn switchable(&self) -> bool {
        self.racks.iter().all(Option::is_some)
    }

    fn current(&self) -> Option<Rack> {
        self.racks[self.selected]
    }

    pub(super) fn selected(&self) -> usize {
        self.selected
    }

    pub(super) fn left(&self) -> [Option<u8>; 2] {
        self.racks.map(|rack| rack.map(|rack| rack.left))
    }
}

pub(super) fn load(world: &mut World, id: u64, kinds: &'static [Kind]) -> Racks {
    let mut racks = kinds.iter().filter_map(|kind| {
        let weapon = kind
            .weapons
            .iter()
            .find_map(|name| crate::script_player::weapon_named(world, name).ok())?;
        world.missile_launch_facts(weapon)?;
        kind.launcher(world, id, 0)?;
        Some(Rack {
            weapon,
            kind,
            left: kind.rounds,
            reload_at_ms: None,
        })
    });
    Racks {
        racks: [racks.next(), racks.next()],
        ..Racks::default()
    }
}

pub(super) fn sights(world: &mut World, client: u32, frame: &Airframe) -> [Option<u64>; 2] {
    if !frame.armed() {
        return [None; 2];
    }
    let turret = frame.turret.is_some();
    let (material, size) = if turret && !frame.door_gun() {
        RETICLE
    } else {
        GUN_RETICLE
    };
    let sight = hud::centered_shader(world, client, material, size).ok();
    if let Some(sight) = sight.filter(|_| !frame.aims_outside()) {
        let _ = show_reticle(world, sight, false);
    }
    [sight, turret.then(|| label(world, client, frame)).flatten()]
}

fn label(world: &mut World, client: u32, frame: &Airframe) -> Option<u64> {
    let text = hud::centered_text(world, client, frame.racks.current()?.kind.label).ok()?;
    hud::store_field(world, text, "y", &Value::Float(LABEL_DROP)).ok()?;
    Some(text)
}

pub(super) fn show_reticle(world: &mut World, reticle: u64, shown: bool) -> Result<(), String> {
    let alpha = if shown { 1.0 } else { 0.0 };
    hud::store_field(world, reticle, "alpha", &Value::Float(alpha))
}

pub(crate) fn switch(world: &mut World, client: u32) {
    let Some(vehicle) = world
        .round_script
        .players
        .get(&client)
        .and_then(|slot| slot.piloting.as_ref())
        .map(|pilot| pilot.vehicle)
    else {
        return;
    };
    let Some(frame) = airframe_mut(world, vehicle)
        .filter(|frame| frame.racks.switchable() && frame.view != View::Door)
    else {
        return;
    };
    frame.racks.selected ^= 1;
    let frame = *frame;
    let text = label(world, client, &frame);
    let old = world
        .round_script
        .players
        .get_mut(&client)
        .and_then(|slot| slot.piloting.as_mut())
        .and_then(|pilot| std::mem::replace(&mut pilot.sights[1], text));
    if let Some(old) = old {
        hud::destroy(world, old);
    }
}

pub(super) fn operate(
    world: &mut World,
    id: u64,
    pilot: Option<crate::ClientId>,
    target: Option<Vec3>,
    trigger: bool,
) -> Result<(), String> {
    let now = players::now_ms(world) as i32;
    if let Some(frame) = airframe_mut(world, id) {
        for rack in frame.racks.racks.iter_mut().flatten() {
            rack.reload(now);
        }
    }
    let (Some(frame), Some(pilot)) = (airframe(world, id), pilot) else {
        return Ok(());
    };
    if frame.gunning() {
        let tracking = target.and_then(|point| targeting::acquire(world, pilot, point, now));
        if let Some(frame) = airframe_mut(world, id) {
            frame.racks.tracking = tracking;
        }
    }
    if let Some(target) = target {
        guide(world, pilot, target);
    }
    let Some(Rack {
        weapon, kind, left, ..
    }) = frame
        .racks
        .current()
        .filter(|rack| trigger && rack.left > 0 && now >= frame.racks.next_shot_ms)
    else {
        return Ok(());
    };
    if let Some(frame) = airframe_mut(world, id) {
        frame.racks.next_shot_ms = now + kind.interval_ms;
        if let Some(rack) = &mut frame.racks.racks[frame.racks.selected] {
            rack.spend(now);
        }
    }
    let (tag, from) = kind
        .launcher(world, id, usize::from(left % 2))
        .ok_or("helicopter has no missile racks")?;
    let aim = bore(from, target, pose(world, id).1);
    let end = Vec3::from_array(from) + aim * AIM_RANGE;
    let speed = Vec3::from_array(world.round_script.vehicles[&id].velocity).dot(aim);
    let carried = (aim * speed.max(0.0)).to_array();
    let missile = weapons::launch(world, pilot, weapon, from, end.to_array(), carried)?;
    let shot = turrets::Shot {
        weapon,
        origin: from,
        direction: aim.to_array(),
        ..Default::default()
    };
    match tag {
        Some(tag) => turrets::announce_shot(world, id, tag, shot, None),
        None => turrets::announce_shot_in_place(world, id, shot),
    }
    if kind.guided
        && let Some(lased) = lased(world, pilot)
    {
        lased.push(missile);
    }
    Ok(())
}

fn lased(world: &mut World, pilot: crate::ClientId) -> Option<&mut Vec<Value>> {
    let slot = world.round_script.players.get_mut(&pilot.0)?;
    Some(&mut slot.piloting.as_mut()?.lased)
}

fn guide(world: &mut World, pilot: crate::ClientId, target: Vec3) {
    let Some(mut missiles) = lased(world, pilot).map(std::mem::take) else {
        return;
    };
    let point = Value::Vector(target.to_array());
    missiles.retain(|missile| guidance::aim_at(world, missile, &point).is_ok());
    if let Some(lased) = lased(world, pilot) {
        *lased = missiles;
    }
}
