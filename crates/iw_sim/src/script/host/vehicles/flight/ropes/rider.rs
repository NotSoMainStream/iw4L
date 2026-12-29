use super::*;
use crate::door_gun::{ROPE_REACH, ROPE_SLIDE, rope_travel};

pub(super) const CLIP: &str = "bh_player_drop";
const GUIDE: &str = "fastrope_arms";
const ARMS: &str = "viewhands_player_";
const BORROWED_ARMS: &str = "us_army";
const LOOK_YAW: [f32; 2] = [-40.0, 18.0];
const LOOK_PITCH: f32 = 30.0;
pub(super) const QUEUE: f32 = 3.0;
const LEAVE_SEAT: f32 = 5.2;
const REACH_ROPE: f32 = 1.0;
const HANDS_SHOWN: [f32; 2] = [ROPE_REACH, 0.22];
const GRIP: [f32; 2] = [ROPE_REACH, 0.32];
const GRIP_EASE: f32 = 0.5;
const TURN_START: f32 = ROPE_SLIDE - 0.4;
const TURN_END: f32 = 0.5;
const ROPE_DISTANCE: f32 = 11.0;
const GRIP_PITCH: f32 = 12.0;
const PALMS: [&str; 6] = [
    "j_mid_ri_1",
    "j_mid_ri_2",
    "j_thumb_ri_2",
    "j_mid_le_1",
    "j_mid_le_2",
    "j_thumb_le_2",
];
const ROPE_JOINTS: u32 = 83;
const TOUCH_DOWN: f32 = 0.8;
const EYE_HEIGHT: f32 = 60.0;
const STEP: f32 = 18.0;
const RING: f32 = 24.0;
const RINGS: u32 = 10;
const AROUND: u32 = 12;
const HEADROOM: f32 = 200.0;
const COVER: u32 =
    crate::bullet_collision::MASK_PHYS_WORLD & !crate::bullet_collision::CONTENTS_BODY;

#[derive(Clone, Copy, Debug)]
pub(super) struct Rider {
    pub(super) client: u32,
    slide: Option<Slide>,
}

#[derive(Clone, Copy, Debug)]
struct Slide {
    guide: u64,
    arms: u64,
    seat: crate::LinkedWeaponView,
    hover: Vec3,
    facing: Option<[f32; 3]>,
    shorter: f32,
    aside: Vec3,
    spot: Vec3,
    down: bool,
    door_height: Option<f32>,
}

impl Rider {
    pub(super) fn new(client: u32) -> Self {
        Self {
            client,
            slide: None,
        }
    }

    pub(super) fn sliding(&self) -> bool {
        self.slide.is_some()
    }

    pub(super) fn models(&self) -> impl Iterator<Item = u64> + use<> {
        self.slide
            .into_iter()
            .flat_map(|slide| [slide.guide, slide.arms])
    }

    pub(super) fn begin(
        &mut self,
        world: &mut World,
        vehicle: u64,
        skip: f32,
    ) -> Result<(), String> {
        let id = crate::ClientId(self.client);
        let seat = world
            .client_meta(id)
            .and_then(|meta| meta.linked_weapon_view)
            .ok_or("the side gun has no camera")?;
        let landing = landing(world, vehicle, CLIP)?;
        let spot = landing_spot(world, vehicle).unwrap_or(landing.ground + Vec3::Z);
        let arms = arms(world, id).ok_or("no first-person arms for the rope")?;
        let guide = attach(world, vehicle, CABIN, GUIDE, CLIP, skip)?;
        if let Some(entity) = world.round_script.entities.get_mut(&guide) {
            entity.hidden = true;
        }
        let arms = match attach(world, vehicle, CABIN, &arms, CLIP, skip) {
            Ok(arms) => arms,
            Err(error) => {
                world.round_script.delete_entity(guide);
                return Err(error);
            }
        };
        if let Some(entity) = world.round_script.entities.get_mut(&arms) {
            entity.hidden = true;
        }
        diag::info!(
            Sim,
            "ropes: the player takes the rope with {:?}",
            world.round_script.object_field(arms, "model")
        );
        sound(world, seat.origin, "fastrope_start_plr");
        let panel = world
            .round_script
            .players
            .get_mut(&self.client)
            .and_then(|slot| slot.piloting.as_mut())
            .map(|pilot| (std::mem::take(&mut pilot.sights), pilot.panel.take()));
        if let Some((sights, panel)) = panel {
            let panel = panel.into_iter().flat_map(panel::Panel::elements);
            for element in sights.into_iter().flatten().chain(panel) {
                hud::destroy(world, element);
            }
        }
        self.slide = Some(Slide {
            guide,
            arms,
            seat,
            hover: pose(world, vehicle).0,
            facing: None,
            shorter: landing.full - landing.drop,
            aside: Vec3::ZERO,
            spot,
            down: false,
            door_height: None,
        });
        Ok(())
    }

    pub(super) fn advance(
        &mut self,
        world: &mut World,
        vehicle: u64,
        rope: Option<u64>,
    ) -> Result<bool, String> {
        let Some(slide) = self.slide.as_mut() else {
            return Ok(true);
        };
        if let Ok(landing) = landing(world, vehicle, CLIP) {
            slide.shorter = landing.full - landing.drop;
        }
        for model in [slide.guide, slide.arms] {
            animations::shorten_drop(world, model, slide.shorter);
        }
        let mut tag = |model, name| {
            presence::tag_world(world, model, name)
                .map(|(at, axis)| (Vec3::from_array(at), axis))
                .ok_or_else(|| format!("the rope arms have no {name}"))
        };
        let (eye, axis) = tag(slide.guide, "tag_view")?;
        let mut hands = Vec3::ZERO;
        for name in PALMS {
            hands += tag(slide.arms, name)?.0 / PALMS.len() as f32;
        }
        let left = animations::seconds_left(world, slide.arms, ROPE_TREE, CLIP)?;
        let grip = ease((GRIP[0] - left) / GRIP_EASE) * ease((left - GRIP[1]) / GRIP_EASE);
        let anchor = rope.and_then(|rope| rope_at(world, rope, hands.z));
        if let Some(rope) = anchor {
            slide.aside += (rope - hands).with_z(0.0);
        }
        slide.aside *= grip;
        for model in [slide.guide, slide.arms] {
            animations::move_aside(world, model, [slide.aside.x, slide.aside.y]);
        }
        if left <= TOUCH_DOWN && !slide.down {
            slide.down = true;
            if let Ok(spot) = landing_spot(world, vehicle) {
                slide.spot = spot;
            }
        }
        if let Some(entity) = world.round_script.entities.get_mut(&slide.arms) {
            entity.shown_to = if (HANDS_SHOWN[1]..=HANDS_SHOWN[0]).contains(&left) {
                1u64.checked_shl(self.client).unwrap_or(0)
            } else {
                0
            };
            if left <= ROPE_SLIDE && entity.loop_sound.is_none() {
                entity.loop_sound = Some("fastrope_loop_plr".into());
            }
        }
        let share = ease((LEAVE_SEAT - left) / REACH_ROPE);
        let mut facing = math_iw4::axis_to_angles(axis);
        let turn = ease((TURN_START - left) / (TURN_START - TURN_END));
        facing[0] = math_iw4::angle_subtract(facing[0], 0.0);
        facing[0] += (GRIP_PITCH - facing[0]) * grip;
        let catch = pulse(left, ROPE_SLIDE - 0.19, 0.19);
        let brake = pulse(left, 1.03, 0.48);
        let brace = pulse(left, 0.53, 0.32);
        let sway = (left * 4.3).sin() * grip;
        facing[0] += 3.0 * catch + 4.0 * brake + 5.0 * brace;
        facing[2] += 1.4 * sway - 2.0 * catch + 1.1 * brake;
        let blend = |i: usize| {
            let seat = slide.seat.angles[i];
            seat + math_iw4::angle_subtract(facing[i], seat) * share
        };
        let facing = [blend(0), slide.seat.angles[1] + 360.0 * turn, blend(2)];
        let id = crate::ClientId(self.client);
        let view = world
            .player(id)
            .map(|ps| ps.viewangles)
            .ok_or("the player on the rope is gone")?;
        let [pitch, yaw] = slide.facing.map_or([0.0; 2], |before| {
            [0, 1].map(|i| math_iw4::angle_subtract(view[i], before[i]))
        });
        let view = [
            facing[0] + pitch.clamp(-LOOK_PITCH, LOOK_PITCH),
            facing[1] + yaw.clamp(LOOK_YAW[0], LOOK_YAW[1]),
            facing[2],
        ];
        slide.facing = Some(facing);
        links::write_view(world, self.client, [view[0], view[1], 0.0]);

        if left <= 0.05 {
            let at = slide.spot;
            release(world, self.client, Some(at));
            links::write_view(world, self.client, [view[0], view[1], 0.0]);
            sound(world, at.to_array(), "fastrope_end_plr");
            diag::info!(Sim, "ropes: the player landed at {at:.0}");
            return Ok(false);
        }

        if left <= 0.21 {
            world.set_origin(id, slide.spot.to_array());
        }
        let landed = ease(1.0 - left / TOUCH_DOWN);
        let (sin, cos) = facing[1].to_radians().sin_cos();
        let ahead = Vec3::new(cos, sin, 0.0);
        let at_rope = anchor.unwrap_or(slide.spot).with_z(eye.z) - ahead * ROPE_DISTANCE;
        let eye = at_rope.lerp(slide.spot + Vec3::Z * EYE_HEIGHT, landed);
        let eye = if left <= LEAVE_SEAT - REACH_ROPE {
            let top = *slide.door_height.get_or_insert(eye.z);
            eye.with_z(top + (slide.spot.z + EYE_HEIGHT - top) * rope_travel(left))
        } else {
            eye
        };
        let eye = eye + ahead.cross(Vec3::Z) * (0.65 * sway)
            - Vec3::Z * (1.8 * catch + 1.3 * brake + 6.0 * brace);
        let seat = Vec3::from_array(slide.seat.origin) + pose(world, vehicle).0 - slide.hover;
        world.client_meta_mut(id).linked_weapon_view = Some(crate::LinkedWeaponView {
            entity_num: self.client as i32,
            origin: seat.lerp(eye, share).to_array(),
            angles: view,
        });
        Ok(true)
    }
}

fn pulse(left: f32, center: f32, width: f32) -> f32 {
    ease(1.0 - (left - center).abs() / width)
}

fn ease(share: f32) -> f32 {
    let share = share.clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

fn arms(world: &World, client: crate::ClientId) -> Option<String> {
    let worn = world
        .client_meta(client)
        .and_then(|meta| meta.viewmodel.as_deref())
        .unwrap_or("");
    world
        .models_starting(ARMS)
        .max_by_key(|name| {
            let kind = &name[ARMS.len()..];
            let alike = kind
                .split('_')
                .filter(|word| worn.split('_').any(|part| part == *word))
                .count();
            (
                alike,
                !kind.ends_with("_bloody"),
                kind != BORROWED_ARMS,
                std::cmp::Reverse(name.len()),
            )
        })
        .map(str::to_owned)
}

pub(super) fn landing_spot(world: &mut World, vehicle: u64) -> Result<Vec3, String> {
    let ground = landing(world, vehicle, CLIP)?.ground + Vec3::Z * STEP;
    let exclude = owner(world, vehicle);
    let trace =
        |start, end, mask| sweep(world, start, end, PLAYER_MINS, PLAYER_MAXS, mask, exclude);
    (0..=RINGS)
        .flat_map(|ring| {
            let around = if ring == 0 { 1 } else { AROUND };
            (0..around).map(move |i| {
                let turn = std::f32::consts::TAU * i as f32 / around as f32;
                Vec3::new(turn.cos(), turn.sin(), 0.0) * RING * ring as f32
            })
        })
        .find_map(|aside| {
            let over = ground + aside;
            let way = trace(ground, over, FIRM_GROUND);
            if way.startsolid != 0 || way.fraction < 1.0 {
                return None;
            }
            let below = over - Vec3::Z * STEP * 3.0;
            let floor = trace(over, below, MASK_PLAYER_SOLID);
            if floor.startsolid != 0 || floor.fraction >= 1.0 || floor.normal[2] < 0.7 {
                return None;
            }
            let spot = over.lerp(below, floor.fraction) + Vec3::Z * 0.125;
            let above = trace(spot + Vec3::Z * STEP, spot + Vec3::Z * HEADROOM, COVER);
            (above.startsolid == 0 && above.fraction >= 1.0).then_some(spot)
        })
        .ok_or_else(|| "No room for you to land here".into())
}

fn rope_at(world: &mut World, rope: u64, height: f32) -> Option<Vec3> {
    let mut above: Option<Vec3> = None;
    for joint in 1..=ROPE_JOINTS {
        let (at, _) = presence::tag_world(world, rope, &format!("ropejoint{joint:02}_ri"))?;
        let at = Vec3::from_array(at);
        if let Some(above) = above.filter(|above| above.z >= height && at.z < height) {
            return Some(above.lerp(at, (above.z - height) / (above.z - at.z)));
        }
        above = Some(at);
    }
    None
}

fn sound(world: &mut World, at: [f32; 3], alias: &str) {
    if let Err(error) = natives::engine::play_sound_at(world, at, alias) {
        diag::warn!(Sim, "ropes: {alias}: {error}");
    }
}
