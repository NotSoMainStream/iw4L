#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalPlayerProfile {
    pub take_cover_warnings: i32,
    pub intel_found: u64,
    pub has_ever_played_sp: bool,
    pub auto_aim: bool,
    pub save_generation: u64,
    pub percent_complete_sp: u8,
    pub percent_complete_mp: u8,
    pub percent_complete_so: u8,
    pub highest_mission: i32,
    pub cheat_points: i32,
    pub mission_difficulty: [u8; 50],
}

impl Default for LocalPlayerProfile {
    fn default() -> Self {
        Self {
            take_cover_warnings: -1,
            intel_found: 0,
            has_ever_played_sp: false,
            auto_aim: true,
            save_generation: 0,
            percent_complete_sp: 0,
            percent_complete_mp: 0,
            percent_complete_so: 0,
            highest_mission: 0,
            cheat_points: 0,
            mission_difficulty: [b'0'; 50],
        }
    }
}

impl LocalPlayerProfile {
    pub fn request_save(&mut self) {
        self.save_generation = self.save_generation.wrapping_add(1);
    }

    pub fn intel_is_found(&self, number: i32) -> bool {
        (1..=64).contains(&number) && self.intel_found & (1u64 << (number - 1)) != 0
    }

    pub fn set_intel_found(&mut self, number: i32) {
        if (1..=64).contains(&number) {
            self.intel_found |= 1u64 << (number - 1);
        }
    }

    pub fn get_int(&self, name: &str) -> Option<i32> {
        if name.eq_ignore_ascii_case("takeCoverWarnings") {
            Some(self.take_cover_warnings)
        } else if name.eq_ignore_ascii_case("hasEverPlayed_SP") {
            Some(i32::from(self.has_ever_played_sp))
        } else if name.eq_ignore_ascii_case("autoAim") {
            Some(i32::from(self.auto_aim))
        } else if name.eq_ignore_ascii_case("highestMission") {
            Some(self.highest_mission)
        } else if name.eq_ignore_ascii_case("cheatPoints") {
            Some(self.cheat_points)
        } else {
            self.get(name).map(i32::from)
        }
    }

    pub fn set_int(&mut self, name: &str, value: i32) -> bool {
        if name.eq_ignore_ascii_case("takeCoverWarnings") {
            self.take_cover_warnings = value;
            true
        } else if name.eq_ignore_ascii_case("hasEverPlayed_SP") {
            self.has_ever_played_sp = value != 0;
            true
        } else if name.eq_ignore_ascii_case("autoAim") {
            self.auto_aim = value != 0;
            true
        } else if name.eq_ignore_ascii_case("highestMission") {
            self.highest_mission = value;
            true
        } else if name.eq_ignore_ascii_case("cheatPoints") {
            self.cheat_points = value;
            true
        } else {
            self.set(name, value as u8)
        }
    }

    pub const MISSION_DIFFICULTY: &str = "missionhighestdifficulty";

    pub fn get_text(&self, name: &str) -> Option<String> {
        name.eq_ignore_ascii_case(Self::MISSION_DIFFICULTY)
            .then(|| {
                self.mission_difficulty
                    .iter()
                    .copied()
                    .map(char::from)
                    .collect()
            })
    }

    pub fn set_text(&mut self, name: &str, text: &str) -> bool {
        if !name.eq_ignore_ascii_case(Self::MISSION_DIFFICULTY)
            || text.len() > self.mission_difficulty.len()
            || !text.bytes().all(|digit| digit.is_ascii_digit())
        {
            return false;
        }
        self.mission_difficulty.fill(b'0');
        self.mission_difficulty[..text.len()].copy_from_slice(text.as_bytes());
        true
    }

    pub const ALL_FIELDS: [&str; 8] = [
        "percentcompletesp",
        "percentcompletemp",
        "percentcompleteso",
        "takecoverwarnings",
        "haseverplayed_sp",
        "autoaim",
        "highestmission",
        "cheatpoints",
    ];

    pub const PROGRESS_FIELDS: [&str; 2] = ["highestmission", "cheatpoints"];

    pub const FIELDS: [&str; 3] = [
        "percentcompletesp",
        "percentcompletemp",
        "percentcompleteso",
    ];

    pub fn get(&self, name: &str) -> Option<u8> {
        if name.eq_ignore_ascii_case(Self::FIELDS[0]) {
            Some(self.percent_complete_sp)
        } else if name.eq_ignore_ascii_case(Self::FIELDS[1]) {
            Some(self.percent_complete_mp)
        } else if name.eq_ignore_ascii_case(Self::FIELDS[2]) {
            Some(self.percent_complete_so)
        } else {
            None
        }
    }

    pub fn set(&mut self, name: &str, value: u8) -> bool {
        let slot = if name.eq_ignore_ascii_case(Self::FIELDS[0]) {
            &mut self.percent_complete_sp
        } else if name.eq_ignore_ascii_case(Self::FIELDS[1]) {
            &mut self.percent_complete_mp
        } else if name.eq_ignore_ascii_case(Self::FIELDS[2]) {
            &mut self.percent_complete_so
        } else {
            return false;
        };
        *slot = value;
        true
    }
}
