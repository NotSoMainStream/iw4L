use asset_game::FontDef;
use hud_iw4::HudElemPlacement;
use sim::flight_hmd::{Attitude, Motion, Readings, SIZE};

use crate::draw2d::{Draw2dCmd, Draw2dOp, Draw2dProvenance};
use crate::font_overlay::HUD_SMALL_FONT;
use crate::images::HUD_CHROME_NAMESPACE;

struct Pen<'a> {
    cmds: &'a mut Vec<Draw2dCmd>,
    center: [f32; 2],
    unit: f32,
    ink: [f32; 4],
    font: Option<&'a FontDef>,
    provenance: Draw2dProvenance,
}

impl Pen<'_> {
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) {
        let u = self.unit;
        self.cmds.push(Draw2dCmd::stretch_pic(
            [
                self.center[0] + x * u,
                self.center[1] + y * u,
                (w * u).max(1.0),
                (h * u).max(1.0),
            ],
            color,
            "white".to_owned(),
            HUD_CHROME_NAMESPACE,
            self.provenance.clone(),
            1,
        ));
    }

    fn line(&mut self, a: [f32; 2], b: [f32; 2], thickness: f32) {
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let steps = if dx.abs() < 0.01 || dy.abs() < 0.01 {
            1
        } else {
            (dx.abs().max(dy.abs()) / 1.5).ceil() as usize
        };
        for (extra, color) in [
            (0.95, [0.06, 0.09, 0.07, self.ink[3] * 0.82]),
            (0.0, self.ink),
        ] {
            let width = thickness + extra;
            for i in 0..steps {
                let t = i as f32 / steps as f32;
                let next = (i + 1) as f32 / steps as f32;
                let x = (a[0] + dx * t).min(a[0] + dx * next);
                let y = (a[1] + dy * t).min(a[1] + dy * next);
                self.rect(
                    x - width * 0.5,
                    y - width * 0.5,
                    dx.abs() / steps as f32 + width,
                    dy.abs() / steps as f32 + width,
                    color,
                );
            }
        }
    }

    fn text(&mut self, text: &str, x: f32, y: f32, size: f32) {
        let Some(font) = self.font else { return };
        let scale = size * self.unit / font.pixel_height.max(1) as f32;
        let w = crate::chrome::text_width(font, text) as f32 * scale;
        self.cmds.push(Draw2dCmd {
            material_namespace: HUD_CHROME_NAMESPACE,
            x: self.center[0] + x * self.unit - w * 0.5,
            y: self.center[1] + y * self.unit,
            w: scale,
            h: scale,
            s0: 0.0,
            t0: 0.0,
            s1: 1.0,
            t1: 1.0,
            color: self.ink,
            material: asset_core::AssetRef::bare_name(&font.material).to_owned(),
            op: Draw2dOp::TextRun {
                font: HUD_SMALL_FONT.to_owned(),
                scale,
                text: text.to_owned(),
                loc_key: String::new(),
                style: crate::draw2d::TEXT_STYLE_HUDELEM,
                fx: None,
                glow: None,
            },
            provenance: self.provenance.clone(),
            layer: 1,
        });
    }

    fn diamond(&mut self, x: f32, y: f32, radius: f32) {
        let points = [
            [x, y - radius],
            [x + radius, y],
            [x, y + radius],
            [x - radius, y],
            [x, y - radius],
        ];
        for edge in points.windows(2) {
            self.line(edge[0], edge[1], 0.8);
        }
    }

    fn brackets(&mut self, x: f32, y: f32, half_w: f32, half_h: f32) {
        for side in [-1.0, 1.0] {
            let edge = x + side * half_w;
            self.line([edge, y - half_h], [edge, y + half_h], 0.9);
            for end in [-1.0, 1.0] {
                self.line(
                    [edge, y + end * half_h],
                    [edge - side * 4.0, y + end * half_h],
                    0.9,
                );
            }
        }
    }

    fn attitude(&mut self, attitude: Attitude) {
        let angle = i32::from(attitude.heading);
        self.text("HDG", 0.0, -114.0, 8.0);
        self.text(&format!("{angle:03}"), 0.0, -102.0, 12.0);
        self.brackets(0.0, -106.0, 15.0, 7.0);
        self.line([0.0, -97.0], [0.0, -93.0], 1.0);
        for tick in (angle - 40..=angle + 40).filter(|tick| tick % 5 == 0) {
            let x = (tick - angle) as f32 * 2.1;
            if x.abs() < 25.0 {
                continue;
            }
            let major = tick % 10 == 0;
            self.line([x, -94.0], [x, if major { -88.0 } else { -91.0 }], 0.8);
            if major {
                self.text(&format!("{:03}", tick.rem_euclid(360)), x, -97.0, 8.0);
            }
        }

        let roll = f32::from(attitude.roll);
        for mark in [-30.0_f32, -15.0, 0.0, 15.0, 30.0] {
            let (sin, cos) = mark.to_radians().sin_cos();
            self.line(
                [sin * 35.0, -56.0 - cos * 24.0],
                [sin * 40.0, -56.0 - cos * 29.0],
                0.9,
            );
        }
        let (sin, cos) = roll.clamp(-35.0, 35.0).to_radians().sin_cos();
        self.diamond(sin * 33.0, -56.0 - cos * 20.0, 2.5);
        let (sin, cos) = (-roll).to_radians().sin_cos();
        let rotate = |x: f32, y: f32| [x * cos - y * sin, x * sin + y * cos];
        let pitch = f32::from(attitude.pitch);
        for mark in (-80_i32..=80).step_by(10) {
            let y = (pitch - mark as f32) * 2.5;
            if y.abs() > 48.0 {
                continue;
            }
            let outer = if mark == 0 { 41.0 } else { 28.0 };
            for side in [-1.0_f32, 1.0] {
                let a = rotate(side * 16.0, y);
                let b = rotate(side * outer, y);
                if mark < 0 {
                    let middle = rotate(side * (outer + 16.0) * 0.5, y);
                    let gap = rotate(side * ((outer + 16.0) * 0.5 + 3.0), y);
                    self.line(a, middle, 0.7);
                    self.line(gap, b, 0.7);
                } else {
                    self.line(a, b, if mark == 0 { 1.05 } else { 0.7 });
                }
                if mark != 0 {
                    let [x, yy] = rotate(side * (outer + 9.0), y + 2.0);
                    self.text(&format!("{mark}"), x, yy, 7.5);
                }
            }
        }
        self.diamond(0.0, 0.0, 6.0);
        self.rect(-0.75, -0.75, 1.5, 1.5, self.ink);
        for side in [-1.0, 1.0] {
            self.line([side * 8.0, 0.0], [side * 12.0, 0.0], 0.85);
        }
    }

    fn readings(&mut self, readings: Readings) {
        for (x, title, value, unit) in [
            (-102.0, "GS", readings.speed.to_string(), "MPH"),
            (
                102.0,
                "AGL",
                readings
                    .clearance
                    .map_or_else(|| "---".to_owned(), |v| v.to_string()),
                "FT",
            ),
        ] {
            self.text(title, x, -27.0, 9.0);
            self.brackets(x, -15.0, 22.0, 9.0);
            self.text(&value, x, -11.0, 15.0);
            self.text(unit, x, 3.0, 8.0);
        }
        if readings.low {
            let before = self.ink;
            self.ink = [1.0, 0.77, 0.31, before[3]];
            self.text("LOW CLEARANCE", 0.0, 91.0, 11.0);
            self.ink = before;
        }
    }

    fn motion(&mut self, motion: Motion) {
        self.text(&format!("{:+} FPM", motion.climb), 102.0, 18.0, 9.0);
        let speed = f32::from(motion.right).hypot(f32::from(motion.forward));
        if speed > 15.0 {
            return;
        }
        let x = -102.0;
        let y = 61.0;
        self.brackets(x, y, 31.0, 12.0);
        self.text("DRIFT", x, y - 15.0, 8.0);
        self.rect(x - 1.0, y - 1.0, 2.0, 2.0, self.ink);
        let vx = f32::from(motion.right) * 1.6;
        let vy = -f32::from(motion.forward) * 0.65;
        self.line([x, y], [x + vx, y + vy], 0.8);
        self.diamond(x + vx, y + vy, 2.8);
    }
}

pub(crate) fn draw(
    cmds: &mut Vec<Draw2dCmd>,
    placed: &HudElemPlacement,
    channel: usize,
    bits: u32,
    color: [f32; 4],
    font: Option<&FontDef>,
    provenance: Draw2dProvenance,
) {
    let mut pen = Pen {
        cmds,
        center: [placed.x + placed.w * 0.5, placed.y + placed.h * 0.5],
        unit: placed.h / SIZE[1] as f32 * 1.22,
        ink: color,
        font,
        provenance,
    };
    match channel {
        0 => pen.attitude(Attitude::decode(bits)),
        1 => pen.readings(Readings::decode(bits)),
        2 => pen.motion(Motion::decode(bits)),
        _ => {}
    }
}
