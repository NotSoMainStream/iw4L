use super::*;
use crate::flight_hmd::{self, Attitude, Motion, Readings};
use crate::weapon_panel::{self, Gun, WeaponPanel};

const FROM_EDGE: [f32; 2] = [-20.0, -29.0];
const LABEL_BELOW: f32 = 3.0;
const LABEL_SCALE: f32 = 0.9;
const INK: [f32; 3] = [1.0; 3];
const LABEL_INK: [f32; 3] = [1.0, 1.0, 0.62];
const HMD_INK: [f32; 3] = [0.72, 0.91, 0.65];
const GROUND_RANGE: f32 = 24000.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Panel {
    drawing: Option<u64>,
    labels: [Option<u64>; 2],
    shown: Option<WeaponPanel>,
    hmd: Option<Hmd>,
}

impl Panel {
    pub(super) fn elements(self) -> impl Iterator<Item = u64> {
        self.drawing
            .into_iter()
            .chain(self.labels.into_iter().flatten())
            .chain(self.hmd.into_iter().flat_map(|hmd| hmd.elements))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Hmd {
    elements: [u64; 3],
    shown: Option<[u32; 3]>,
}

impl Hmd {
    fn open(world: &mut World, client: u32) -> Option<Self> {
        let mut elements = Vec::new();
        for material in flight_hmd::MATERIALS {
            let Ok(id) = hud::centered_shader(world, client, material, 1) else {
                for id in elements {
                    hud::destroy(world, id);
                }
                return None;
            };
            elements.push(id);
            for (name, value) in [
                ("color", Value::Vector(HMD_INK)),
                ("alpha", Value::Float(0.0)),
                ("hidewheninmenu", Value::Int(1)),
                ("hidewhendead", Value::Int(1)),
            ] {
                let _ = hud::store_field(world, id, name, &value);
            }
        }
        Some(Self {
            elements: elements.try_into().ok()?,
            shown: None,
        })
    }
}

fn instruments(world: &mut World, client: u32, vehicle: u64) -> Option<[u32; 3]> {
    let view = world.player(crate::ClientId(client))?.viewangles;
    let velocity = Vec3::from_array(world.round_script.vehicles.get(&vehicle)?.velocity);
    let (origin, angles) = pose(world, vehicle);
    let north = world
        .round_script
        .engine
        .worldspawn
        .get("northyaw")
        .and_then(|yaw| yaw.trim().parse::<f32>().ok())
        .unwrap_or(0.0);
    let clearance = hull(world, vehicle).ok().and_then(|(center, half)| {
        let start = origin + rotated(center, angles);
        let trace = sweep(
            world,
            start,
            start - Vec3::Z * GROUND_RANGE,
            [0.0; 3],
            [0.0; 3],
            crate::bullet_collision::MASK_PHYS_WORLD,
            owner(world, vehicle),
        );
        (trace.fraction < 1.0)
            .then(|| ((GROUND_RANGE * trace.fraction - half.z).max(0.0) / 12.0).round() as u16)
    });
    let speed = (velocity.with_z(0.0).length() / MPH).round() as u8;
    let climb = (velocity.z * 5.0).round() as i16;
    let (forward, right, _) = math_iw4::angle_vectors([0.0, view[1], 0.0]);
    let drift = |axis: [f32; 3]| (velocity.dot(Vec3::from_array(axis)) / MPH).round() as i16;
    let attitude = Attitude {
        heading: (north - angles[1]).rem_euclid(360.0).round() as u16 % 360,
        pitch: (-math_iw4::angle_subtract(view[0], 0.0)).round() as i16,
        roll: math_iw4::angle_subtract(angles[2], 0.0).round() as i16,
    };
    let readings = Readings {
        speed,
        clearance,
        low: clearance.is_some_and(|alt| alt < 12 && (climb < -90 || speed > 15)),
    };
    let motion = Motion {
        climb,
        forward: drift(forward),
        right: drift(right),
    };
    Some([attitude.encode(), readings.encode(), motion.encode()])
}

fn update_hmd(world: &mut World, client: u32, frame: &Airframe) {
    let Some(pilot) = world
        .round_script
        .players
        .get(&client)
        .and_then(|slot| slot.piloting.as_ref())
    else {
        return;
    };
    let Some(hmd) = pilot.panel.and_then(|panel| panel.hmd) else {
        return;
    };
    let vehicle = pilot.vehicle;
    let reticle = pilot.sights[0];
    let readings = (frame.view == View::Cockpit)
        .then(|| instruments(world, client, vehicle))
        .flatten();
    if hmd.shown == readings {
        return;
    }
    if hmd.shown.is_some() != readings.is_some() {
        let alpha = if readings.is_some() { 0.94 } else { 0.0 };
        for id in hmd.elements {
            let _ = hud::store_field(world, id, "alpha", &Value::Float(alpha));
        }
        if let Some(reticle) = reticle {
            let shown = readings.is_none()
                && (frame.view == View::Door || frame.view == View::Chase && frame.aims_outside());
            let _ = missiles::show_reticle(world, reticle, shown);
        }
    }
    if let Some(values) = readings {
        for (i, (id, value)) in hmd.elements.into_iter().zip(values).enumerate() {
            if hmd.shown.is_none_or(|before| before[i] != value) {
                hud::draw_value(world, id, value as f32, flight_hmd::SIZE);
            }
        }
    }
    if let Some(hmd) = world
        .round_script
        .players
        .get_mut(&client)
        .and_then(|slot| slot.piloting.as_mut())
        .and_then(|pilot| pilot.panel.as_mut())
        .and_then(|panel| panel.hmd.as_mut())
    {
        hmd.shown = readings;
    }
}

fn weapons(frame: &Airframe, trigger: bool) -> WeaponPanel {
    let gun = match frame.turret {
        Some(gun) if gun.door => Gun::Side,
        Some(_) => Gun::Chain,
        None => Gun::Twin,
    };
    let manned = !frame.door_gun() || frame.view == View::Door;
    WeaponPanel {
        gun,
        manned,
        firing: manned && trigger,
        racks: frame.racks.left(),
        selected: frame.racks.selected() as u8,
    }
}

pub(super) fn open(world: &mut World, client: u32, frame: &Airframe) -> Option<Panel> {
    let drawing = if frame.armed() {
        Some(hud::centered_shader(world, client, weapon_panel::MATERIAL, 1).ok()?)
    } else {
        None
    };
    let mut place = |id: u64, fields: &[(&str, Value)]| {
        for (name, value) in fields {
            let _ = hud::store_field(world, id, name, value);
        }
    };
    if let Some(drawing) = drawing {
        place(
            drawing,
            &[
                ("horzalign", Value::string("right_adjustable")),
                ("vertalign", Value::string("bottom_adjustable")),
                ("alignx", Value::string("right")),
                ("aligny", Value::string("bottom")),
                ("x", Value::Float(FROM_EDGE[0])),
                ("y", Value::Float(FROM_EDGE[1])),
                ("color", Value::Vector(INK)),
                ("hidewheninmenu", Value::Int(1)),
            ],
        );
    }
    let triggers = [
        frame.armed().then_some("[{+attack}]"),
        frame.racks.loaded().then_some("[{+speed_throw}]"),
    ];
    let labels = triggers.map(|text| {
        let id = hud::centered_text(world, client, text?).ok()?;
        for (name, value) in [
            ("horzalign", Value::string("right_adjustable")),
            ("vertalign", Value::string("bottom_adjustable")),
            ("aligny", Value::string("top")),
            ("y", Value::Float(FROM_EDGE[1] + LABEL_BELOW)),
            ("fontscale", Value::Float(LABEL_SCALE)),
            ("color", Value::Vector(LABEL_INK)),
            ("hidewheninmenu", Value::Int(1)),
        ] {
            let _ = hud::store_field(world, id, name, &value);
        }
        Some(id)
    });
    Some(Panel {
        drawing,
        labels,
        shown: None,
        hmd: Hmd::open(world, client),
    })
}

pub(super) fn update(world: &mut World, client: u32, frame: &Airframe, trigger: bool) {
    update_hmd(world, client, frame);
    let weapons = weapons(frame, trigger);
    let Some(panel) = world
        .round_script
        .players
        .get_mut(&client)
        .and_then(|slot| slot.piloting.as_mut())
        .and_then(|pilot| pilot.panel.as_mut())
    else {
        return;
    };
    let before = panel.shown.replace(weapons);
    if before == Some(weapons) {
        return;
    }
    let Panel {
        drawing: Some(drawing),
        labels,
        ..
    } = *panel
    else {
        return;
    };
    let size = [weapons.width(), weapon_panel::HEIGHT];
    hud::draw_value(world, drawing, weapons.encode(), size);
    if before.is_some_and(|before| {
        before.selected == weapons.selected && before.manned == weapons.manned
    }) {
        return;
    }
    let selected = usize::from(weapons.selected);
    let middles = [
        weapons.gun.width() / 2,
        weapons.rack_start(selected) + weapons.rack_width(selected) / 2,
    ];
    let usable = [weapons.manned, weapons.racks_manned()];
    for ((label, middle), usable) in labels.into_iter().zip(middles).zip(usable) {
        let Some(label) = label else { continue };
        let x = FROM_EDGE[0] - (weapons.width() - middle) as f32;
        let _ = hud::store_field(world, label, "x", &Value::Float(x));
        let alpha = if usable { 1.0 } else { 0.0 };
        let _ = hud::store_field(world, label, "alpha", &Value::Float(alpha));
    }
}
