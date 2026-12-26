pub const MATERIAL: &str = "helicopter_weapons";
pub const HEIGHT: i32 = 58;
pub const GUN_WIDTH: i32 = 38;
pub const ROCKETS: u8 = 8;
pub const MISSILES: u8 = 4;
pub const ROCKET_STEP: i32 = 10;
pub const MISSILE_STEP: i32 = 13;
pub const RACK_GAP: i32 = 10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Gun {
    #[default]
    Twin,
    Chain,
    Side,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WeaponPanel {
    pub gun: Gun,
    pub manned: bool,
    pub firing: bool,
    pub racks: [Option<u8>; 2],
    pub selected: u8,
}

const RACK_BITS: i32 = 4;
const RACK_MASK: i32 = (1 << RACK_BITS) - 1;

impl WeaponPanel {
    pub fn encode(self) -> f32 {
        let rack = |left: Option<u8>| left.map_or(0, |left| i32::from(left) + 1);
        let bits = self.gun as i32
            | i32::from(self.manned) << 2
            | i32::from(self.firing) << 3
            | i32::from(self.selected) << 4
            | rack(self.racks[0]) << 5
            | rack(self.racks[1]) << (5 + RACK_BITS);
        bits as f32
    }

    pub fn decode(value: f32) -> Self {
        let bits = value as i32;
        let rack = |shift: i32| u8::try_from((bits >> shift & RACK_MASK) - 1).ok();
        Self {
            gun: match bits & 3 {
                0 => Gun::Twin,
                1 => Gun::Chain,
                _ => Gun::Side,
            },
            manned: bits & 4 != 0,
            firing: bits & 8 != 0,
            selected: (bits >> 4 & 1) as u8,
            racks: [rack(5), rack(5 + RACK_BITS)],
        }
    }

    pub fn rack_size(rack: usize) -> (u8, i32) {
        if rack == 0 {
            (ROCKETS, ROCKET_STEP)
        } else {
            (MISSILES, MISSILE_STEP)
        }
    }

    pub fn rack_width(rack: usize) -> i32 {
        let (rounds, step) = Self::rack_size(rack);
        i32::from(rounds) * step + RACK_GAP
    }

    pub fn width(self) -> i32 {
        let racks = (0..2).filter(|rack| self.racks[*rack].is_some());
        GUN_WIDTH
            + racks
                .map(|rack| Self::rack_width(rack) + RACK_GAP)
                .sum::<i32>()
    }

    pub fn rack_start(self, rack: usize) -> i32 {
        let before = (0..rack).filter(|rack| self.racks[*rack].is_some());
        GUN_WIDTH
            + RACK_GAP
            + before
                .map(|rack| Self::rack_width(rack) + RACK_GAP)
                .sum::<i32>()
    }
}

pub fn shown(rounds: u8, left: u8, slot: u8) -> bool {
    let from_edge = slot.min(rounds - 1 - slot) * 2 + u8::from(slot >= rounds / 2);
    from_edge >= rounds - left.min(rounds)
}
