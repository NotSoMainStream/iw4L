use std::collections::BTreeSet;
use std::fs::File;
use std::io::{BufWriter, Write as _};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::SimWorld as World;
use crate::script::{ArrayKey, Value};

pub const USAGE: &str =
    "probe hurt <vehicletype> <amount> | kill <axis|allies> | aim <vehicletype|off>";

const REPORT_MS: i64 = 1000;
const BYSTANDER_MS: i64 = 5000;
const LISTED_AT_MS: i64 = 1000;

enum Order {
    Hurt { kind: String, amount: i32 },
    Kill { team: u8 },
}

struct Probe {
    path: PathBuf,
    build: String,
    out: Option<BufWriter<File>>,
    unwritten: bool,
    commands: bool,
    started: Instant,
    now: i64,
    opened: bool,
    listed: bool,
    seen: BTreeSet<String>,
    fired: BTreeSet<(u64, String)>,
    orders: Vec<Order>,
    aim: Option<String>,
}

static PROBE: OnceLock<Mutex<Probe>> = OnceLock::new();
static FRAMES: AtomicU32 = AtomicU32::new(0);
static FRAME_TIME_US: AtomicU32 = AtomicU32::new(0);
static WORST_FRAME_US: AtomicU32 = AtomicU32::new(0);

pub fn record(path: PathBuf, build: &str, commands: bool) {
    let _ = PROBE.set(Mutex::new(Probe {
        path,
        build: build.to_owned(),
        out: None,
        unwritten: false,
        commands,
        started: Instant::now(),
        now: 0,
        opened: false,
        listed: false,
        seen: BTreeSet::new(),
        fired: BTreeSet::new(),
        orders: Vec::new(),
        aim: None,
    }));
}

pub fn frame(time: Duration) {
    if PROBE.get().is_some() {
        let time = time.as_micros().min(1_000_000) as u32;
        FRAMES.fetch_add(1, Ordering::Relaxed);
        FRAME_TIME_US.fetch_add(time, Ordering::Relaxed);
        WORST_FRAME_US.fetch_max(time, Ordering::Relaxed);
    }
}

fn probe() -> Option<MutexGuard<'static, Probe>> {
    PROBE.get()?.lock().ok()
}

impl Probe {
    fn tick(&mut self, now: i64) {
        if now < self.now {
            self.row("reload", &[]);
            self.opened = false;
            self.listed = false;
            self.seen.clear();
            self.fired.clear();
        }
        self.now = now;
    }

    fn row(&mut self, kind: &str, fields: &[&str]) {
        if self.out.is_none() {
            let Ok(file) = File::create(&self.path) else {
                return;
            };
            let mut out = BufWriter::new(file);
            let clock = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |time| time.as_secs());
            let _ = writeln!(out, "session\t0\t{clock}\t{}", self.build);
            self.started = Instant::now();
            self.out = Some(out);
        }
        let now = self.now;
        let Some(out) = self.out.as_mut() else {
            return;
        };
        let _ = write!(out, "{kind}\t{now}");
        for field in fields {
            let _ = write!(out, "\t{}", field.replace(['\t', '\n', '\r'], " "));
        }
        let _ = writeln!(out);
        self.unwritten = true;
    }

    fn flush(&mut self) {
        if std::mem::take(&mut self.unwritten)
            && let Some(out) = self.out.as_mut()
        {
            let _ = out.flush();
        }
    }
}

pub fn seen(name: &str) -> bool {
    probe().is_some_and(|probe| probe.seen.contains(name))
}

pub fn missed(name: &str) {
    if let Some(mut probe) = probe() {
        probe.row("missed", &[name]);
    }
}

pub fn order(args: &[String]) -> Result<String, String> {
    let Some(mut probe) = probe().filter(|probe| probe.commands) else {
        return Err("start the game with IW4L_PROBE=<file>".into());
    };
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["hurt", kind, amount] => {
            let amount = amount
                .parse()
                .ok()
                .filter(|amount| *amount > 0)
                .ok_or(USAGE)?;
            probe.orders.push(Order::Hurt {
                kind: (*kind).to_owned(),
                amount,
            });
        }
        ["kill", "axis"] => probe.orders.push(Order::Kill { team: 1 }),
        ["kill", "allies"] => probe.orders.push(Order::Kill { team: 2 }),
        ["aim", "off"] => probe.aim = None,
        ["aim", kind] => probe.aim = Some((*kind).to_owned()),
        _ => return Err(USAGE.into()),
    }
    Ok(args.join(" "))
}

pub(crate) fn error(site: &str, function: &str, fault: &str) {
    if let Some(mut probe) = probe() {
        probe.row("error", &[site, function, fault]);
    }
}

pub(crate) fn notified(
    world: &mut World,
    receiver: &Value,
    name: &str,
    arguments: &[Value],
    now: i64,
) {
    let Some(mut probe) = probe() else {
        return;
    };
    probe.tick(now);
    let Value::Object(object) = *receiver else {
        return;
    };
    if object == 0 {
        if !probe.seen.contains(name) {
            probe.seen.insert(name.to_owned());
            probe.row("notify", &[name]);
        }
        return;
    }
    if name != "trigger" {
        return;
    }
    let class = class(world, object);
    if !class.starts_with("trigger") {
        return;
    }
    let by = match arguments.first() {
        Some(Value::Object(by)) => self::class(world, *by),
        _ => String::new(),
    };
    if probe.fired.insert((object, by.clone())) {
        let target = text(world, object, "targetname");
        let flag = text(world, object, "script_flag");
        probe.row(
            "trigger",
            &[&object.to_string(), &class, &target, &flag, &by],
        );
    }
}

pub(crate) fn update(world: &mut World) {
    let Some(mut probe) = probe() else {
        return;
    };
    let now = world
        .step_request
        .as_ref()
        .map_or(0, |request| crate::level_time_ms(request.tick)) as i64;
    probe.tick(now);
    if !probe.opened {
        probe.opened = true;
        let level = world
            .match_script
            .dvars
            .get("mapname")
            .cloned()
            .unwrap_or(String::new());
        probe.row("level", &[&level]);
    }
    if !probe.listed && now >= LISTED_AT_MS {
        probe.listed = true;
        list(&mut probe, world);
    }
    if now % REPORT_MS == 0 {
        report(&mut probe, world);
    }
    let orders = std::mem::take(&mut probe.orders);
    let aim = probe.aim.clone();
    probe.flush();
    drop(probe);
    if !world.cheats_enabled() {
        return;
    }
    if let Some(kind) = aim {
        aim_at(world, &kind);
    }
    for order in orders {
        match order {
            Order::Hurt { kind, amount } => {
                for object in vehicles(world, &kind) {
                    hurt(world, object, amount);
                }
            }
            Order::Kill { team } => {
                for object in actors(world, team) {
                    let health = number(world, object, "health").max(1);
                    hurt(world, object, health.saturating_add(100));
                }
            }
        }
    }
}

fn list(probe: &mut Probe, world: &mut World) {
    if let Value::Array(array) = world.round_script.object_field(0, "start_arrays") {
        let starts: Vec<String> = world
            .round_script
            .vm
            .arrays
            .get(&array)
            .into_iter()
            .flat_map(|values| values.keys())
            .filter_map(|key| match key {
                ArrayKey::String(name) => Some(name.to_string()),
                ArrayKey::Integer(_) => None,
            })
            .collect();
        for start in starts {
            probe.row("start", &[&start]);
        }
    }
    let triggers: Vec<u64> = world
        .round_script
        .entities
        .iter()
        .filter(|(_, entity)| entity.classname.starts_with("trigger"))
        .map(|(object, _)| *object)
        .collect();
    for object in triggers {
        let class = class(world, object);
        let target = text(world, object, "targetname");
        let flag = text(world, object, "script_flag");
        let origin = place(origin(world, object));
        probe.row(
            "volume",
            &[&object.to_string(), &class, &target, &flag, &origin],
        );
    }
}

fn report(probe: &mut Probe, world: &mut World) {
    let frames = FRAMES.swap(0, Ordering::Relaxed);
    let total = FRAME_TIME_US.swap(0, Ordering::Relaxed);
    let worst = WORST_FRAME_US.swap(0, Ordering::Relaxed);
    let rate = f64::from(frames) * 1_000_000.0 / f64::from(total.max(1));
    let clock = probe.started.elapsed().as_secs_f32();
    probe.row(
        "frames",
        &[
            &format!("{clock:.1}"),
            &format!("{rate:.0}"),
            &format!("{:.1}", f64::from(worst) / 1000.0),
        ],
    );
    let local = crate::ClientId(0);
    let bystanders = probe.commands || probe.now % BYSTANDER_MS == 0;
    if let Some(player) = world.player(local).copied() {
        let weapon = crate::script_player::weapon_name(world, player.weapon).to_string();
        let meta = world.client_meta(local);
        let god = meta.is_some_and(|meta| meta.god_mode);
        let stage = match meta.map(|meta| meta.lifecycle) {
            Some(crate::ClientLifecycle::Alive) => None,
            Some(crate::ClientLifecycle::Dead | crate::ClientLifecycle::RespawnPending) => {
                Some("dead")
            }
            _ => Some("not spawned"),
        };
        let flying = world
            .round_script
            .players
            .get(&local.0)
            .and_then(|slot| slot.piloting.as_ref())
            .map(|pilot| pilot.vehicle);
        let mut state = Vec::new();
        if god {
            state.push("god".to_owned());
        }
        if let Some(stage) = stage {
            state.push(stage.to_owned());
        }
        if player.pm_type == playerstate_iw4::PM_TYPE_NOCLIP {
            state.push("noclip".to_owned());
        }
        if let Some(heli) = flying {
            state.push(format!("flying {}", text(world, heli, "model")));
        }
        let state = state.join(", ");
        probe.row(
            "player",
            &[
                &place(Some(player.origin)),
                &player.health.to_string(),
                &weapon,
                &format!("{:.0} {:.0}", player.viewangles[0], player.viewangles[1]),
                &state,
            ],
        );
    }
    if !bystanders {
        return;
    }
    for client in world.client_ids_sorted() {
        if client != local
            && let Some(player) = world.player(client).copied()
        {
            let at = place(Some(player.origin));
            let id = client.0.to_string();
            probe.row("client", &[&id, &at, &player.health.to_string()]);
        }
    }
    for object in vehicles(world, "") {
        let kind = text(world, object, "vehicletype");
        let at = place(origin(world, object));
        let health = number(world, object, "health").to_string();
        probe.row("vehicle", &[&object.to_string(), &kind, &at, &health]);
    }
    for (team, name) in [(1, "axis"), (2, "allies")] {
        for object in actors(world, team) {
            let at = place(origin(world, object));
            probe.row("actor", &[&object.to_string(), name, &at]);
        }
    }
}

fn aim_at(world: &mut World, kind: &str) {
    let Some(target) = vehicles(world, kind).first().copied() else {
        return;
    };
    let Some(target) = origin(world, target) else {
        return;
    };
    let Some(player) = world.player(crate::ClientId(0)) else {
        return;
    };
    let eye = [
        player.origin[0],
        player.origin[1],
        player.origin[2] + player.view_height_current,
    ];
    let view = math_iw4::vect_to_angles(std::array::from_fn(|axis| target[axis] - eye[axis]));
    super::players::links::write_view(world, 0, view);
}

fn hurt(world: &mut World, object: u64, amount: i32) {
    let Some(point) = origin(world, object) else {
        return;
    };
    let weapon = crate::script_player::weapon_named(world, "stinger")
        .or_else(|_| {
            world
                .player(crate::ClientId(0))
                .map(|player| player.weapon)
                .ok_or(())
        })
        .unwrap_or(0);
    let hit = super::entity_damage::ObjectHit {
        amount,
        attacker: super::players::player_object(world, 0),
        inflictor: Value::Undefined,
        means: "MOD_PROJECTILE",
        weapon,
        point,
        dir: [0.0, 0.0, -1.0],
        bone: None,
        hitloc: 0,
        flags: 0,
    };
    super::entity_damage::damage_object(world, object, &hit);
}

fn vehicles(world: &mut World, kind: &str) -> Vec<u64> {
    let objects: Vec<u64> = world.round_script.vehicles.keys().copied().collect();
    objects
        .into_iter()
        .filter(|object| {
            number(world, *object, "health") > 0
                && text(world, *object, "vehicletype").contains(kind)
        })
        .collect()
}

fn actors(world: &World, team: u8) -> Vec<u64> {
    let runtime = &world.round_script;
    runtime
        .actors
        .iter()
        .filter(|(object, actor)| {
            actor.alive
                && runtime
                    .sentients
                    .get(object)
                    .is_some_and(|sentient| sentient.team == team)
        })
        .map(|(object, _)| *object)
        .collect()
}

fn class(world: &World, object: u64) -> String {
    world
        .round_script
        .entities
        .get(&object)
        .map(|entity| entity.classname.to_string())
        .unwrap_or(String::new())
}

fn text(world: &mut World, object: u64, field: &str) -> String {
    match world.round_script.object_field(object, field) {
        Value::String(value) => value.to_string(),
        _ => String::new(),
    }
}

fn number(world: &mut World, object: u64, field: &str) -> i32 {
    match world.round_script.object_field(object, field) {
        Value::Int(value) => value,
        Value::Float(value) => value as i32,
        _ => 0,
    }
}

fn origin(world: &mut World, object: u64) -> Option<[f32; 3]> {
    match world.round_script.object_field(object, "origin") {
        Value::Vector(origin) => Some(origin),
        _ => None,
    }
}

fn place(origin: Option<[f32; 3]>) -> String {
    origin.map_or_else(String::new, |[x, y, z]| format!("{x:.0} {y:.0} {z:.0}"))
}
