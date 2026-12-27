pub const MATERIAL: &str = "helicopter_weapons";
pub const HEIGHT: i32 = 42;
pub const PODS: u8 = 2;
pub const LITTLE_BIRD_TUBES: u8 = 7;
pub const APACHE_TUBES: u8 = 19;
pub const POD_GAP: i32 = 4;
pub const MISSILES: u8 = 4;
pub const MISSILE_STEP: i32 = 15;
pub const MISSILE_GAP: i32 = 7;
const GROUP_GAP: i32 = 12;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Gun {
    #[default]
    Twin,
    Chain,
    Side,
}

impl Gun {
    pub fn width(self) -> i32 {
        match self {
            Gun::Twin => 62,
            Gun::Chain | Gun::Side => 76,
        }
    }

    pub fn tubes(self) -> u8 {
        match self {
            Gun::Twin => LITTLE_BIRD_TUBES,
            Gun::Chain | Gun::Side => APACHE_TUBES,
        }
    }

    pub fn pod_width(self) -> i32 {
        match self {
            Gun::Twin => 30,
            Gun::Chain | Gun::Side => 36,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WeaponPanel {
    pub gun: Gun,
    pub manned: bool,
    pub firing: bool,
    pub racks: [Option<u8>; 2],
    pub selected: u8,
}

const RACK_BITS: i32 = 6;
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

    pub fn racks_manned(self) -> bool {
        self.gun != Gun::Side || !self.manned
    }

    pub fn rack_width(self, rack: usize) -> i32 {
        if rack == 0 {
            i32::from(PODS) * self.gun.pod_width() + POD_GAP
        } else {
            i32::from(MISSILES) * MISSILE_STEP + MISSILE_GAP
        }
    }

    pub fn width(self) -> i32 {
        self.rack_start(self.racks.len()) - GROUP_GAP
    }

    pub fn rack_start(self, rack: usize) -> i32 {
        let before = (0..rack).filter(|rack| self.racks[*rack].is_some());
        self.gun.width()
            + GROUP_GAP
            + before
                .map(|rack| self.rack_width(rack) + GROUP_GAP)
                .sum::<i32>()
    }
}

pub fn pods(left: u8) -> [u8; PODS as usize] {
    [left / PODS, left.div_ceil(PODS)]
}

pub fn missile_shown(left: u8, slot: u8) -> bool {
    let from_edge = slot.min(MISSILES - 1 - slot) * 2 + u8::from(slot >= MISSILES / 2);
    from_edge >= MISSILES - left.min(MISSILES)
}
