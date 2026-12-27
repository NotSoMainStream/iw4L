pub const MATERIALS: [&str; 3] = [
    "helicopter_hmd_attitude",
    "helicopter_hmd_readings",
    "helicopter_hmd_motion",
];
pub const SIZE: [i32; 2] = [320, 240];

#[derive(Clone, Copy, Debug)]
pub struct Attitude {
    pub heading: u16,
    pub pitch: i16,
    pub roll: i16,
}

impl Attitude {
    pub fn encode(self) -> u32 {
        u32::from(self.heading % 360)
            | ((self.pitch.clamp(-80, 80) + 80) as u32) << 9
            | ((self.roll.clamp(-63, 63) + 63) as u32) << 17
    }

    pub fn decode(bits: u32) -> Self {
        Self {
            heading: (bits & 511) as u16 % 360,
            pitch: ((bits >> 9) & 255) as i16 - 80,
            roll: ((bits >> 17) & 127) as i16 - 63,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Readings {
    pub speed: u8,
    pub clearance: Option<u16>,
    pub low: bool,
}

impl Readings {
    pub fn encode(self) -> u32 {
        u32::from(self.speed)
            | (self.clearance.map_or(4095, |alt| u32::from(alt.min(4094)))) << 8
            | u32::from(self.low) << 20
    }

    pub fn decode(bits: u32) -> Self {
        let altitude = ((bits >> 8) & 4095) as u16;
        Self {
            speed: bits as u8,
            clearance: (altitude != 4095).then_some(altitude),
            low: bits & (1 << 20) != 0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Motion {
    pub climb: i16,
    pub forward: i16,
    pub right: i16,
}

impl Motion {
    pub fn encode(self) -> u32 {
        let byte = |value: i16| u32::from((value.clamp(-127, 127) + 127) as u8);
        byte(self.climb / 30) | byte(self.forward) << 8 | byte(self.right) << 16
    }

    pub fn decode(bits: u32) -> Self {
        let signed = |shift: u32| ((bits >> shift) & 255u32) as i16 - 127;
        Self {
            climb: signed(0) * 30,
            forward: signed(8),
            right: signed(16),
        }
    }
}
