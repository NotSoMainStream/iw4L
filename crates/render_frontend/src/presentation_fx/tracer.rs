use std::collections::HashMap;

use asset_game::{OwnedTracerDef, TracerDefinitions};
use assets::{AssetEdge, TracerSpace};
use entity_iw4::{Trajectory, evaluate_trajectory};
use fx::{
    FxMsec, LE_MOVING_TRACER, LE_TR_LINEAR, LocalEntityPool, LocalEntitySlot, tracer_travel_msec,
};
use fx_iw4::{
    FX_BEAM_ADD_CAP, FX_TRACER_FIRST_PERSON_MAX_WIDTH, FX_TRACER_MIN_DIST, FxBeamTess,
    beam_segment_count, vec3_normalize,
};
use glam::Vec3;

const MOUNTED_GUN_MUZZLE_VELOCITY: f32 = 33_600.0;

type TracerShotHistory = HashMap<(Option<sim::FireCause>, u32, u32, u16), (i32, u16, Option<bool>)>;

#[derive(Default)]
pub struct PreparedTracers(pub TracerDefinitions);

#[derive(Clone, Copy, Debug)]
pub struct TracerPellet {
    pub cause: Option<sim::FireCause>,
    pub source_id: u32,
    pub correlation: u32,
    pub pellet: u16,
}

impl TracerPellet {
    fn key(self) -> (Option<sim::FireCause>, u32, u32, u16) {
        if self.cause.is_some() {
            (self.cause, 0, 0, self.pellet)
        } else {
            (None, self.source_id, self.correlation, self.pellet)
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ShotBarrel {
    pub number: u32,
    pub bone: u16,
    pub muzzle: [f32; 3],
}

pub type ShotBarrels = HashMap<u32, ShotBarrel>;

#[derive(Clone, Copy, Debug)]
pub struct TracerSegment {
    pub pellet: TracerPellet,
    pub start: [f32; 3],
    pub end: [f32; 3],
    pub own_shot: bool,
    pub barrel: Option<ShotBarrel>,
}

#[derive(Default)]
pub struct TracerDrawGate {
    counts: HashMap<u32, u8>,

    shots: TracerShotHistory,
}

impl TracerDrawGate {
    pub fn maintain(&mut self, now: i32) {
        self.shots
            .retain(|_, (at, _, _)| (0..5000).contains(&now.wrapping_sub(*at)));
    }

    pub fn first_segment_of_pellet(
        &mut self,
        pellet: TracerPellet,
        segment: u16,
        now: i32,
    ) -> bool {
        let key = pellet.key();
        if let Some((_, first, _)) = self.shots.get(&key) {
            return *first == segment;
        }
        if self.shots.len() >= 8192 {
            return false;
        }
        self.shots.insert(key, (now, segment, None));
        true
    }

    fn should_spawn_pellet(&mut self, pellet: TracerPellet, draw_interval: u32) -> Option<bool> {
        let key = pellet.key();
        let (_, _, previous) = self.shots.get(&key)?;
        if let Some(selected) = previous {
            return Some(*selected);
        }
        let selected = self.should_spawn(pellet.source_id, draw_interval);
        if let Some(slot) = self.shots.get_mut(&key) {
            slot.2 = Some(selected);
        }
        Some(selected)
    }

    pub fn should_spawn(&mut self, source_id: u32, draw_interval: u32) -> bool {
        if draw_interval == 0 {
            return false;
        }
        let period = draw_interval.min(255) as u8;
        let entry = self.counts.entry(source_id).or_insert(0);
        if *entry == 0 || period < *entry {
            *entry = period;
        }
        *entry = entry.saturating_sub(1);
        if *entry != 0 {
            return false;
        }
        *entry = period;
        true
    }
}

pub struct QueuedBeam {
    pub tess: FxBeamTess,
    pub material: Option<usize>,
}

#[derive(Default)]
pub struct TracerWorld {
    pub pool: LocalEntityPool,
    pub queued: Vec<QueuedBeam>,
}

impl TracerWorld {
    pub fn live_count(&self) -> usize {
        self.pool.live_count()
    }

    pub fn tr_time_min(&self) -> Option<i32> {
        self.pool.tr_time_min()
    }

    pub fn end_time_min(&self) -> Option<i32> {
        self.pool.end_time_min()
    }

    pub fn follow_barrels(&mut self, muzzle: impl Fn(u32, u16) -> Option<[f32; 3]>) {
        for tracer in self.pool.live_mut() {
            let Some(from) = tracer
                .barrel
                .and_then(|(number, bone)| muzzle(number, bone))
            else {
                continue;
            };
            let from = Vec3::from_array(from);
            let velocity = Vec3::from_array(tracer.pos_tr_delta);
            let seconds = tracer.tracer_clip_dist / velocity.length();
            let path = Vec3::from_array(tracer.pos_tr_base) + velocity * seconds - from;
            if path.length() <= FX_TRACER_MIN_DIST {
                continue;
            }
            tracer.pos_tr_base = from.to_array();
            tracer.pos_tr_delta = (path / seconds).to_array();
            tracer.tracer_clip_dist = path.length();
        }
    }
}

#[derive(Debug)]
pub enum TracerSpawnSkip {
    NoDef,
    Interval,
    Short,
    HistoryCapacity,
}

impl TracerWorld {
    pub fn try_spawn(
        &mut self,
        gate: &mut TracerDrawGate,
        catalog: &TracerDefinitions,
        tracer: AssetEdge<TracerSpace>,
        segment: TracerSegment,
        clock: FxMsec,
    ) -> Result<(), TracerSpawnSkip> {
        let Some(def) = tracer.bound_index().and_then(|index| catalog.def_at(index)) else {
            return Err(TracerSpawnSkip::NoDef);
        };

        match gate.should_spawn_pellet(segment.pellet, def.draw_interval) {
            Some(true) => {}
            Some(false) => return Err(TracerSpawnSkip::Interval),
            None => return Err(TracerSpawnSkip::HistoryCapacity),
        }
        spawn_moving_tracer(
            self,
            def,
            segment.start,
            segment.end,
            segment.own_shot,
            segment.barrel,
            clock,
        )
        .map_err(|_| TracerSpawnSkip::Short)
    }
}

fn spawn_moving_tracer(
    world: &mut TracerWorld,
    def: &OwnedTracerDef,
    start: [f32; 3],
    end: [f32; 3],
    own_shot: bool,
    barrel: Option<ShotBarrel>,
    clock: FxMsec,
) -> Result<(), ()> {
    let delta = [end[0] - start[0], end[1] - start[1], end[2] - start[2]];
    let dist = math_iw4::vec3_length(delta);
    if dist <= FX_TRACER_MIN_DIST || def.speed <= 0.0 {
        return Err(());
    }
    let speed = barrel.map_or(def.speed, |_| MOUNTED_GUN_MUZZLE_VELOCITY);
    let stretch = speed / def.speed;
    let travel = tracer_travel_msec(dist, speed).ok_or(())?;
    let dir = vec3_normalize(delta);
    let mut width = def.beam_width;
    if own_shot {
        width = width.min(FX_TRACER_FIRST_PERSON_MAX_WIDTH);
    }
    world.pool.alloc(LocalEntitySlot {
        le_type: LE_MOVING_TRACER,
        pos_tr_time: clock.0,
        pos_tr_type: LE_TR_LINEAR,
        pos_tr_duration: 0,
        pos_tr_delta: [dir[0] * speed, dir[1] * speed, dir[2] * speed],
        pos_tr_base: start,
        end_time: clock.0.wrapping_add(travel),
        material: def.material.bound_index(),
        tracer_clip_dist: dist,
        beam_length: (def.beam_length * stretch).max(0.0),
        beam_width: width.max(0.0),
        screw_dist: def.screw_dist * stretch,
        screw_radius: def.screw_radius.max(0.0),
        colors: def.colors,
        own_shot,
        barrel: barrel.map(|barrel| (barrel.number, barrel.bone)),
    });
    Ok(())
}

pub fn tick_tracer_beams(world: &mut TracerWorld, clock: FxMsec) {
    world.pool.free_expired(clock);
    world.queued.clear();
    for tr in world.pool.live() {
        let begin = evaluate_trajectory(
            &Trajectory {
                tr_time: tr.pos_tr_time,
                tr_type: tr.pos_tr_type,
                tr_duration: tr.pos_tr_duration,
                tr_delta: tr.pos_tr_delta,
                tr_base: tr.pos_tr_base,
            },
            clock.0,
        );
        let dir = vec3_normalize(tr.pos_tr_delta);
        let start_from_base = [
            begin[0] - tr.pos_tr_base[0],
            begin[1] - tr.pos_tr_base[1],
            begin[2] - tr.pos_tr_base[2],
        ];
        let length_from_base =
            start_from_base[0] * dir[0] + start_from_base[1] * dir[1] + start_from_base[2] * dir[2];
        let remaining = (tr.tracer_clip_dist - length_from_base).max(0.0);
        let beam_len = tr.beam_length.min(remaining).max(0.0);
        if beam_len <= 0.0 {
            continue;
        }
        let end = [
            begin[0] + dir[0] * beam_len,
            begin[1] + dir[1] * beam_len,
            begin[2] + dir[2] * beam_len,
        ];
        if world.queued.len() >= FX_BEAM_ADD_CAP {
            break;
        }
        world.queued.push(QueuedBeam {
            tess: FxBeamTess {
                begin,
                end,
                begin_radius: tr.beam_width,
                end_radius: tr.beam_width,
                colors: tr.colors,
                segment_count: beam_segment_count(beam_len, tr.screw_dist),
                wiggle_dist: tr.screw_radius,
            },
            material: tr.material,
        });
    }
}
