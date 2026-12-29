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
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let u = self.unit;
        self.cmds.push(Draw2dCmd::stretch_pic(
            [
                self.center[0] + x * u,
                self.center[1] + y * u,
                (w * u).max(1.0),
                (h * u).max(1.0),
            ],
            self.ink,
            "white".to_owned(),
            HUD_CHROME_NAMESPACE,
            self.provenance.clone(),
            1,
        ));
    }

    fn line(&mut self, a: [f32; 2], b: [f32; 2], thickness: f32) {
        if (b[0] - a[0]).hypot(b[1] - a[1]) < 0.001 {
            return;
        }
        let point = |[x, y]: [f32; 2]| {
            [
                self.center[0] + x * self.unit,
                self.center[1] + y * self.unit,
            ]
        };
        let a = point(a);
        let b = point(b);
        for (extra, color) in [
            (1.15, [0.045, 0.075, 0.035, self.ink[3] * 0.7]),
            (0.0, self.ink),
        ] {
            self.cmds.push(Draw2dCmd {
                op: Draw2dOp::Line {
                    end: b,
                    thickness: (thickness * self.unit).max(1.0) + extra,
                },
                ..Draw2dCmd::stretch_pic(
                    [a[0], a[1], (b[0] - a[0]).abs(), (b[1] - a[1]).abs()],
                    color,
                    "white".to_owned(),
                    HUD_CHROME_NAMESPACE,
                    self.provenance.clone(),
                    1,
                )
            });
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

    fn right_text(&mut self, text: &str, edge: f32, y: f32, size: f32) {
        let width = self.font.map_or(0.0, |font| {
            crate::chrome::text_width(font, text) as f32 * size / font.pixel_height.max(1) as f32
        });
        self.text(text, edge - width * 0.5, y, size);
    }

    fn circle(&mut self, center: [f32; 2], radius: f32) {
        let point = |step: usize| {
            let angle = step as f32 * std::f32::consts::TAU / 20.0;
            let (sin, cos) = angle.sin_cos();
            [center[0] + cos * radius, center[1] + sin * radius]
        };
        for step in 0..20 {
            self.line(point(step), point(step + 1), 0.6);
        }
    }

    fn heading(&mut self, heading: u16) {
        let heading = i32::from(heading);
        for tick in (heading - 36..=heading + 36).filter(|tick| tick % 5 == 0) {
            let x = (tick - heading) as f32 * 2.3;
            let major = tick % 15 == 0;
            self.line([x, -110.0], [x, if major { -103.0 } else { -106.5 }], 0.6);
            if major && x.abs() > 17.0 {
                self.text(&format!("{:03}", tick.rem_euclid(360)), x, -115.0, 11.0);
            }
        }
        self.text(&format!("{heading:03}"), 0.0, -115.0, 13.0);
        let corners = [
            [-11.0, -126.0],
            [11.0, -126.0],
            [11.0, -112.5],
            [-11.0, -112.5],
        ];
        for edge in 0..4 {
            self.line(corners[edge], corners[(edge + 1) % 4], 0.6);
        }
        self.line([0.0, -109.0], [0.0, -100.0], 0.7);
    }

    fn horizon_line(&mut self, a: [f32; 2], b: [f32; 2]) {
        let mut from = 0.0_f32;
        let mut to = 1.0_f32;
        let delta = [b[0] - a[0], b[1] - a[1]];
        for (axis, low, high) in [(0, -59.0, 59.0), (1, -64.0, 43.0)] {
            if delta[axis].abs() < 0.001 {
                if a[axis] < low || a[axis] > high {
                    return;
                }
            } else {
                let enter = (low - a[axis]) / delta[axis];
                let leave = (high - a[axis]) / delta[axis];
                from = from.max(enter.min(leave));
                to = to.min(enter.max(leave));
            }
        }
        if from < to {
            let point = |t: f32| [a[0] + delta[0] * t, a[1] + delta[1] * t];
            self.line(point(from), point(to), 0.6);
        }
    }

    fn attitude(&mut self, attitude: Attitude) {
        self.heading(attitude.heading);
        let (sin, cos) = (-f32::from(attitude.roll)).to_radians().sin_cos();
        let horizon = f32::from(attitude.pitch) * 2.25;
        let rotate = |x: f32, y: f32| [x * cos - y * sin, x * sin + y * cos];
        for side in [-1.0, 1.0] {
            for (inside, outside) in [(17.0, 27.0), (31.0, 41.0), (45.0, 55.0)] {
                self.horizon_line(
                    rotate(side * inside, horizon),
                    rotate(side * outside, horizon),
                );
            }
            self.horizon_line(
                rotate(side * 55.0, horizon),
                rotate(side * 57.0, horizon + 2.0),
            );
            self.line([side * 7.0, 0.0], [side * 17.0, 0.0], 0.65);
            self.line([side * 17.0, -1.7], [side * 17.0, 1.7], 0.65);
            self.line([0.0, side * 7.0], [0.0, side * 14.0], 0.65);
        }
    }

    fn readings(&mut self, readings: Readings) {
        self.text(&format!("{:03}", readings.speed), -78.0, -2.0, 16.0);
        self.text("GS MPH", -78.0, 9.0, 8.0);
        self.text(
            &readings
                .clearance
                .map_or_else(|| "---".to_owned(), |v| v.to_string()),
            78.0,
            -2.0,
            16.0,
        );
        self.text("AGL FT", 78.0, 9.0, 8.0);
        if let Some(clearance) = readings.clearance {
            let clearance = i32::from(clearance);
            self.line([105.0, -44.0], [105.0, 36.0], 0.65);
            for mark in (clearance - 36..=clearance + 44).filter(|v| *v >= 0 && v % 10 == 0) {
                let y = (clearance - mark) as f32;
                let width = if mark % 50 == 0 { 4.0 } else { 2.5 };
                self.line([105.0 - width, y], [105.0 + width, y], 0.6);
            }
            for (a, b) in [
                ([104.0, 0.0], [112.0, -3.0]),
                ([112.0, -3.0], [112.0, 3.0]),
                ([112.0, 3.0], [104.0, 0.0]),
            ] {
                self.line(a, b, 0.7);
            }
        }
        if readings.low {
            let before = self.ink;
            self.ink = [1.0, 0.77, 0.31, before[3]];
            self.text("LOW CLEARANCE", 0.0, -78.0, 9.0);
            self.ink = before;
        }
    }

    fn motion(&mut self, motion: Motion) {
        let x = (f32::from(motion.right) * 0.75).clamp(-30.0, 30.0);
        let y = 32.0 - (f32::from(motion.forward) * 0.4).clamp(-12.0, 12.0);
        self.circle([x, y], 3.5);
        for side in [-1.0, 1.0] {
            self.line([x + side * 4.0, y], [x + side * 11.0, y], 0.6);
        }
        self.right_text(&format!("{:+} FPM", motion.climb), 98.0, 24.0, 8.0);
        self.line([-24.0, 61.0], [24.0, 61.0], 0.6);
        for tick in [-24.0, 0.0, 24.0] {
            self.line([tick, 58.0], [tick, 64.0], 0.6);
        }
        let ball = (f32::from(motion.right) * 1.05).clamp(-21.0, 21.0);
        self.rect(ball - 1.25, 59.25, 2.5, 3.5);
        self.rect(ball - 1.75, 59.75, 3.5, 2.5);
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
        unit: placed.h / SIZE[1] as f32,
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
