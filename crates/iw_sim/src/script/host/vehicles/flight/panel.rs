use super::*;
use crate::weapon_panel::{self, Gun, WeaponPanel};

const FROM_EDGE: [f32; 2] = [-20.0, -29.0];
const LABEL_BELOW: f32 = 3.0;
const LABEL_SCALE: f32 = 0.9;
const INK: [f32; 3] = [0.9, 0.42, 0.12];
const LABEL_INK: [f32; 3] = [1.0, 1.0, 0.62];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Panel {
    drawing: u64,
    labels: [Option<u64>; 2],
    shown: Option<WeaponPanel>,
}

impl Panel {
    pub(super) fn elements(self) -> impl Iterator<Item = u64> {
        [Some(self.drawing)]
            .into_iter()
            .chain(self.labels)
            .flatten()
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
    if !frame.armed() {
        return None;
    }
    let drawing = hud::centered_shader(world, client, weapon_panel::MATERIAL, 1).ok()?;
    let mut place = |id: u64, fields: &[(&str, Value)]| {
        for (name, value) in fields {
            let _ = hud::store_field(world, id, name, value);
        }
    };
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
    let triggers = [
        Some("[{+attack}]"),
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
    })
}

pub(super) fn update(world: &mut World, client: u32, frame: &Airframe, trigger: bool) {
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
        drawing, labels, ..
    } = *panel;
    let size = [weapons.width(), weapon_panel::HEIGHT];
    hud::draw_value(world, drawing, weapons.encode(), size);
    if before.is_some_and(|before| {
        before.selected == weapons.selected && before.manned == weapons.manned
    }) {
        return;
    }
    let selected = usize::from(weapons.selected);
    let middles = [
        weapon_panel::GUN_WIDTH / 2,
        weapons.rack_start(selected) + WeaponPanel::rack_width(selected) / 2,
    ];
    let alpha = if weapons.manned { 1.0 } else { 0.0 };
    for (label, middle) in labels.into_iter().zip(middles) {
        let Some(label) = label else { continue };
        let x = FROM_EDGE[0] - (weapons.width() - middle) as f32;
        let _ = hud::store_field(world, label, "x", &Value::Float(x));
        let _ = hud::store_field(world, label, "alpha", &Value::Float(alpha));
    }
}
