use crate::draw2d::{Draw2dCmd, Draw2dProvenance};
use crate::images::HudImages;
use crate::weapon_icons::{self, Icon, Models, TWIN_SPREAD};
use glam::Vec2;
use hud_iw4::{HE_TYPE_MATERIAL, HudElemPlacement, copy_in_use_prefix};
use sim::weapon_panel::{
    Gun, HEIGHT, MATERIAL, MISSILE_GAP, MISSILE_STEP, MISSILES, POD_GAP, WeaponPanel,
    missile_shown, pods,
};

const UNSELECTED: f32 = 0.5;
const FIRED: f32 = 0.2;
const FIRING: [f32; 3] = [1.0, 0.925, 0.59];
const LINE: f32 = 1.0;
const LINE_ALPHA: [f32; 2] = [0.37, 0.92];
const LINE_EDGE: f32 = 0.45;
const LINE_INSET: f32 = 1.0;
const GUN_MIDDLE: f32 = 19.0;
const POD_FOOT: f32 = 2.6;
const MISSILE_FOOT: f32 = 3.4;
const TWIN_STEP: f32 = 0.13;

struct Pen<'a> {
    corner: Vec2,
    unit: f32,
    cmds: &'a mut Vec<Draw2dCmd>,
    color: [f32; 4],
    provenance: Draw2dProvenance,
    images: &'a mut HudImages,
    models: Models<'a>,
}

impl Pen<'_> {
    fn size(&mut self, icon: Icon) -> Option<Vec2> {
        weapon_icons::size(self.images, self.models, icon, self.unit)
    }

    fn place(&mut self, x: f32, up: f32) -> Vec2 {
        (self.corner + Vec2::new(x, -up) * self.unit).round()
    }

    fn picture(&mut self, material: &str, at: Vec2, size: Vec2, tint: [f32; 3], alpha: f32) {
        let [r, g, b, a] = self.color;
        self.cmds.push(Draw2dCmd::stretch_pic(
            [at.x, at.y, size.x, size.y],
            [r * tint[0], g * tint[1], b * tint[2], a * alpha],
            material.to_owned(),
            crate::images::HUD_CHROME_NAMESPACE,
            self.provenance.clone(),
            1,
        ));
    }

    fn line(&mut self, x: f32, width: f32, alpha: f32) {
        let from = self.place(x + LINE_INSET, LINE);
        let to = self.place(x + width - LINE_INSET, 0.0);
        let size = (to - from).max(Vec2::ONE);
        let edge = Vec2::ONE;
        let shade = alpha * LINE_EDGE;
        self.picture("white", from - edge, size + 2.0 * edge, [0.0; 3], shade);
        self.picture("white", from, size, [1.0; 3], alpha);
    }

    fn gun(&mut self, panel: WeaponPanel) {
        let tint = if panel.firing { FIRING } else { [1.0; 3] };
        let alpha = if panel.manned { 1.0 } else { UNSELECTED };
        let icon = Icon::Gun(panel.gun);
        if let Some(size) = self.size(icon) {
            let width = panel.gun.width() as f32;
            let length = width / TWIN_SPREAD;
            let twin = [
                (length * 0.5, TWIN_STEP * length),
                (width - length * 0.5, -TWIN_STEP * length),
            ];
            let single = [(width * 0.5, 0.0)];
            let places: &[(f32, f32)] = if panel.gun == Gun::Twin {
                &twin
            } else {
                &single
            };
            for &(middle, above) in places {
                let at = self.place(middle, GUN_MIDDLE + above) - (size * 0.5).floor();
                self.picture(icon.material(), at, size, tint, alpha);
            }
        }
        let line = LINE_ALPHA[usize::from(panel.manned)];
        self.line(0.0, panel.gun.width() as f32, line);
    }

    fn pods(&mut self, gun: Gun, start: f32, left: u8, selected: bool) {
        let alpha = if selected { 1.0 } else { UNSELECTED };
        let count = gun.tubes();
        let sizes = (self.size(Icon::Pod(count)), self.size(Icon::Rocket(count)));
        for (pod, loaded) in pods(left).into_iter().enumerate() {
            let width = gun.pod_width() as f32;
            let x = start + pod as f32 * (width + POD_GAP as f32);
            if let (Some(size), Some(rocket)) = sizes {
                let foot = self.place(x + width * 0.5, POD_FOOT);
                let center = weapon_icons::pod_center(count, self.unit);
                let margin = weapon_icons::margin(self.unit);
                let corner = foot - Vec2::new(center.x, size.y - margin);
                self.picture(Icon::Pod(count).material(), corner, size, [1.0; 3], alpha);
                let fired = usize::from(count - loaded.min(count));
                for tube in weapon_icons::tubes(count, self.unit).skip(fired) {
                    let at = corner + center + tube - rocket * 0.5;
                    self.picture(Icon::Rocket(count).material(), at, rocket, [1.0; 3], alpha);
                }
            }
            self.line(x, width, LINE_ALPHA[usize::from(selected)]);
        }
    }

    fn missiles(&mut self, start: f32, left: u8, selected: bool) {
        let alpha = if selected { 1.0 } else { UNSELECTED };
        let step = MISSILE_STEP as f32;
        let half = f32::from(MISSILES / 2) * step;
        let second = half + MISSILE_GAP as f32;
        if let Some(size) = self.size(Icon::Missile) {
            let margin = weapon_icons::margin(self.unit);
            for slot in 0..MISSILES {
                let column = f32::from(slot % (MISSILES / 2)) + 0.5;
                let side = if slot < MISSILES / 2 { 0.0 } else { second };
                let foot = self.place(start + side + column * step, MISSILE_FOOT);
                let at = foot - Vec2::new((size.x * 0.5).floor(), size.y - margin);
                let fade = if missile_shown(left, slot) {
                    1.0
                } else {
                    FIRED
                };
                self.picture(Icon::Missile.material(), at, size, [1.0; 3], alpha * fade);
            }
        }
        for side in [0.0, second] {
            self.line(start + side, half, LINE_ALPHA[usize::from(selected)]);
        }
    }
}

pub(crate) fn open(meta: &sim::SnapshotMeta, client: sim::ClientId) -> bool {
    meta.for_client(client).is_some_and(|client| {
        [&client.hud_current, &client.hud_archival]
            .into_iter()
            .flat_map(|bank| copy_in_use_prefix(bank))
            .filter(|elem| elem.elem_type == HE_TYPE_MATERIAL)
            .filter_map(|elem| u8::try_from(elem.material_index).ok())
            .any(|index| sim::name_in_occupied(&meta.hud_materials, index) == Some(MATERIAL))
    })
}

pub(crate) fn draw(
    cmds: &mut Vec<Draw2dCmd>,
    placed: &HudElemPlacement,
    value: f32,
    color: [f32; 4],
    provenance: Draw2dProvenance,
    images: &mut HudImages,
    models: Models<'_>,
) {
    let panel = WeaponPanel::decode(value);
    let mut pen = Pen {
        corner: Vec2::new(placed.x, placed.y + placed.h),
        unit: placed.h / HEIGHT as f32,
        cmds,
        color,
        provenance,
        images,
        models,
    };
    pen.gun(panel);
    for (rack, left) in panel.racks.into_iter().enumerate() {
        let Some(left) = left else { continue };
        let start = panel.rack_start(rack) as f32;
        let selected = usize::from(panel.selected) == rack && panel.racks_manned();
        if rack == 0 {
            pen.pods(panel.gun, start, left, selected);
        } else {
            pen.missiles(start, left, selected);
        }
    }
}
