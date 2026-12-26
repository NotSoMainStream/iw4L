use crate::draw2d::{Draw2dCmd, Draw2dOp, Draw2dProvenance};
use hud_iw4::{HE_TYPE_MATERIAL, HudElemPlacement, copy_in_use_prefix};
use sim::weapon_panel::{GUN_WIDTH, Gun, HEIGHT, MATERIAL, RACK_GAP, WeaponPanel, shown};

type Bar = [f32; 4];

const GLOW: f32 = 0.7;
const GLOW_ALPHA: f32 = 0.22;
const FIRING: f32 = 1.3;
const RESTING: f32 = 0.85;
const DIMMED: f32 = 0.4;

const TWIN_GUN: [Bar; 13] = [
    [2.5, 0.0, 11.0, 10.0],
    [5.0, 10.0, 6.0, 3.0],
    [4.8, 13.0, 1.6, 34.0],
    [7.2, 13.0, 1.6, 34.0],
    [9.6, 13.0, 1.6, 34.0],
    [4.0, 28.0, 8.0, 2.0],
    [4.0, 44.0, 8.0, 3.0],
    [0.0, 2.0, 2.5, 1.0],
    [0.0, 2.0, 1.0, 6.0],
    [0.0, 7.0, 2.5, 1.0],
    [13.5, 3.0, 2.0, 1.2],
    [13.5, 6.0, 2.0, 1.2],
    [15.5, 2.0, 1.0, 6.0],
];
const CHAIN_GUN: [Bar; 13] = [
    [17.0, 0.0, 13.0, 12.0],
    [19.5, 12.0, 8.0, 5.0],
    [21.5, 17.0, 4.0, 31.0],
    [20.0, 24.0, 7.0, 2.0],
    [20.0, 48.0, 7.0, 2.0],
    [20.5, 51.0, 6.0, 2.0],
    [20.0, 54.0, 7.0, 2.0],
    [3.0, 1.0, 14.0, 1.2],
    [3.0, 9.0, 14.0, 1.2],
    [3.0, 1.0, 1.2, 9.0],
    [6.6, 1.0, 1.2, 9.0],
    [10.2, 1.0, 1.2, 9.0],
    [13.8, 1.0, 1.2, 9.0],
];
const SIDE_GUN: [Bar; 14] = [
    [15.0, 0.0, 15.0, 13.0],
    [18.0, 13.0, 9.0, 4.0],
    [17.2, 17.0, 2.2, 36.0],
    [21.4, 17.0, 2.2, 36.0],
    [25.6, 17.0, 2.2, 36.0],
    [16.0, 32.0, 13.0, 2.4],
    [16.0, 49.0, 13.0, 3.4],
    [30.0, 3.0, 5.0, 1.6],
    [30.0, 8.0, 5.0, 1.6],
    [1.0, 1.0, 14.0, 1.2],
    [1.0, 9.0, 14.0, 1.2],
    [1.0, 1.0, 1.2, 9.0],
    [5.6, 1.0, 1.2, 9.0],
    [10.2, 1.0, 1.2, 9.0],
];
const ROCKET: [Bar; 6] = [
    [-2.0, 4.0, 4.0, 31.0],
    [-1.5, 35.0, 3.0, 2.0],
    [-1.0, 37.0, 2.0, 2.0],
    [-0.5, 39.0, 1.0, 2.0],
    [-3.5, 3.0, 7.0, 2.0],
    [-2.8, 5.0, 5.6, 2.0],
];
const MISSILE: [Bar; 7] = [
    [-2.8, 4.0, 5.6, 28.0],
    [-2.2, 32.0, 4.4, 2.0],
    [-1.4, 34.0, 2.8, 1.5],
    [-5.0, 3.0, 10.0, 4.0],
    [-4.0, 7.0, 8.0, 2.0],
    [-4.4, 18.0, 8.8, 3.0],
    [-3.6, 21.0, 7.2, 2.0],
];
const TRAY: f32 = 0.7;
const TRAY_END: f32 = 5.0;
const NOTCH: f32 = 1.8;

struct Pen<'a> {
    placed: &'a HudElemPlacement,
    unit: f32,
    cmds: &'a mut Vec<Draw2dCmd>,
    color: [f32; 4],
    provenance: Draw2dProvenance,
}

impl Pen<'_> {
    fn bars(&mut self, at: f32, bars: &[Bar], shade: f32) {
        for (grow, alpha) in [(GLOW, GLOW_ALPHA), (0.0, 1.0)] {
            for bar in bars {
                self.bar(at, bar, grow, alpha, shade);
            }
        }
    }

    fn bar(&mut self, at: f32, &[x, up, w, h]: &Bar, grow: f32, alpha: f32, shade: f32) {
        let edge = |units: f32| (units * self.unit).round();
        let left = self.placed.x + edge(at + x - grow);
        let right = self.placed.x + edge(at + x + w + grow);
        let bottom = self.placed.y + self.placed.h - edge(up - grow);
        let top = self.placed.y + self.placed.h - edge(up + h + grow);
        let [r, g, b, a] = self.color;
        let light = shade.max(1.0);
        self.cmds.push(Draw2dCmd {
            material_namespace: crate::images::HUD_CHROME_NAMESPACE,
            x: left,
            y: top,
            w: (right - left).max(1.0),
            h: (bottom - top).max(1.0),
            s0: 0.0,
            t0: 0.0,
            s1: 1.0,
            t1: 1.0,
            color: [
                (r * light).min(1.0),
                (g * light).min(1.0),
                (b * light).min(1.0),
                a * alpha * shade.min(1.0),
            ],
            material: "white".to_owned(),
            op: Draw2dOp::StretchPic,
            provenance: self.provenance.clone(),
            layer: 1,
        });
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
) {
    let panel = WeaponPanel::decode(value);
    let mut pen = Pen {
        placed,
        unit: placed.h / HEIGHT as f32,
        cmds,
        color,
        provenance,
    };
    let shade = match (panel.manned, panel.firing) {
        (false, _) => DIMMED,
        (true, false) => RESTING,
        (true, true) => FIRING,
    };
    match panel.gun {
        Gun::Twin => {
            pen.bars(0.0, &TWIN_GUN, shade);
            pen.bars(GUN_WIDTH as f32 * 0.5 + 1.0, &TWIN_GUN, shade);
        }
        Gun::Chain => pen.bars(0.0, &CHAIN_GUN, shade),
        Gun::Side => pen.bars(0.0, &SIDE_GUN, shade),
    }
    for (rack, left) in panel.racks.into_iter().enumerate() {
        let Some(left) = left else { continue };
        let (rounds, step) = WeaponPanel::rack_size(rack);
        let shade = if usize::from(panel.selected) == rack {
            1.0
        } else {
            DIMMED
        };
        let start = panel.rack_start(rack) as f32;
        let half = f32::from(rounds / 2) * step as f32;
        for side in 0..2 {
            let at = start + side as f32 * (half + RACK_GAP as f32);
            let end = if side == 0 { half - TRAY } else { 0.0 };
            pen.bars(
                at,
                &[[0.0, 0.0, half, TRAY], [end, 0.0, TRAY, TRAY_END]],
                shade,
            );
        }
        let shape: &[Bar] = if rack == 0 { &ROCKET } else { &MISSILE };
        for slot in 0..rounds {
            let gap = if slot >= rounds / 2 { RACK_GAP } else { 0 };
            let at = start + (i32::from(slot) * step + gap) as f32 + step as f32 * 0.5;
            if shown(rounds, left, slot) {
                pen.bars(at, shape, shade);
            } else {
                pen.bars(at, &[[-TRAY * 0.5, 0.0, TRAY, NOTCH]], shade);
            }
        }
    }
}
