use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::shell::Res;

const USAGE: &str = "usage: probe run <file.probe|dir>... | survey [campaign|specops|MISSION,...] [--seconds N] [--starts] | compare <before> <after>\n       options: --bin PATH, --out DIR, --jobs N, --window, --against DIR";
const CAMPAIGN: &[&str] = &[
    "trainer",
    "roadkill",
    "cliffhanger",
    "airport",
    "favela",
    "invasion",
    "favela_escape",
    "arcadia",
    "oilrig",
    "gulag",
    "dcburning",
    "contingency",
    "dcemp",
    "dc_whitehouse",
    "estate",
    "boneyard",
    "af_caves",
    "af_chase",
    "ending",
];
const SPEC_OPS: &[&str] = &[
    "so_ac130_co_hunted",
    "so_assault_oilrig",
    "so_chopper_invasion",
    "so_crossing_so_bridge",
    "so_defense_invasion",
    "so_defuse_favela_escape",
    "so_demo_so_bridge",
    "so_download_arcadia",
    "so_escape_airport",
    "so_forest_contingency",
    "so_hidden_so_ghillies",
    "so_intel_boneyard",
    "so_juggernauts_favela",
    "so_killspree_favela",
    "so_killspree_invasion",
    "so_killspree_trainer",
    "so_rooftop_contingency",
    "so_sabotage_cliffhanger",
    "so_showers_gulag",
    "so_snowrace1_cliffhanger",
    "so_snowrace2_cliffhanger",
    "so_takeover_estate",
    "so_takeover_oilrig",
];
const TICKS_PER_SECOND: f64 = 20.0;
const WAIT_CHUNK_TICKS: u32 = 200;
const LOAD_SECONDS: u64 = 120;
const FINISHED: &str = "probe-finished";
const RESULTS: &str = "results.tsv";

#[derive(Clone, Debug)]
enum Expect {
    Event(String, Option<f64>),
    NoEvent(String),
    Trigger(String),
    Vehicle(String),
    Destroyed(String),
    Moved(f64),
    Log(String),
    NoLog(String),
    NextMission(String),
    Errors(usize),
}

impl Expect {
    fn parse(line: &str) -> Res<Self> {
        let (kind, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim();
        if rest.is_empty() {
            return Err(format!("expect {kind}: missing value"));
        }
        let value = || rest.to_owned();
        Ok(match kind {
            "event" => match rest.split_once(" before ") {
                Some((name, seconds)) => {
                    Self::Event(name.trim().to_owned(), Some(number(seconds)?))
                }
                None => Self::Event(value(), None),
            },
            "no-event" => Self::NoEvent(value()),
            "trigger" => Self::Trigger(value()),
            "vehicle" => Self::Vehicle(value()),
            "destroyed" => Self::Destroyed(value()),
            "moved" => Self::Moved(number(rest)?),
            "log" => Self::Log(value()),
            "no-log" => Self::NoLog(value()),
            "mission" => Self::NextMission(value()),
            "errors" => Self::Errors(number(rest)? as usize),
            other => return Err(format!("expect {other}: unknown check")),
        })
    }

    fn label(&self) -> String {
        match self {
            Self::Event(name, None) => format!("event {name}"),
            Self::Event(name, Some(by)) => format!("event {name} before {by} s"),
            Self::NoEvent(name) => format!("no event {name}"),
            Self::Trigger(name) => format!("trigger {name}"),
            Self::Vehicle(kind) => format!("vehicle {kind} appears"),
            Self::Destroyed(kind) => format!("vehicle {kind} destroyed"),
            Self::Moved(units) => format!("player moved {units} units"),
            Self::Log(text) => format!("log has \"{text}\""),
            Self::NoLog(text) => format!("log lacks \"{text}\""),
            Self::NextMission(name) => format!("mission {name} loads"),
            Self::Errors(most) => format!("at most {most} script errors"),
        }
    }
}

#[derive(Clone, Debug, Default)]
struct Scenario {
    name: String,
    mission: String,
    start: Option<String>,
    window: bool,
    steps: Vec<String>,
    shots: Vec<String>,
    seconds: f64,
    expects: Vec<Expect>,
    may_fail: bool,
}

impl Scenario {
    fn read(path: &Path) -> Res<Self> {
        let text =
            fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
        let name = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or(String::new());
        Self::parse(&name, &text).map_err(|error| format!("{}: {error}", path.display()))
    }

    fn parse(name: &str, text: &str) -> Res<Self> {
        let mut scenario = Self {
            name: name.to_owned(),
            ..Self::default()
        };
        for (index, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            scenario
                .line(line)
                .map_err(|error| format!("line {}: {error}", index + 1))?;
        }
        if scenario.mission.is_empty() {
            return Err("no `mission` line".into());
        }
        Ok(scenario)
    }

    fn line(&mut self, line: &str) -> Res<()> {
        let (verb, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim();
        match verb {
            "mission" => {
                self.mission = if rest.contains(':') {
                    rest.to_owned()
                } else {
                    format!("iw4:{rest}")
                }
            }
            "start" => self.start = Some(rest.to_owned()),
            "window" => self.window = true,
            "may-fail" => self.may_fail = true,
            "wait" => {
                let seconds = number(rest)?;
                self.seconds += seconds;
                self.wait(ticks(seconds));
            }
            "until" => {
                let (event, seconds) = rest
                    .rsplit_once(char::is_whitespace)
                    .ok_or("until <event> <seconds>")?;
                let seconds = number(seconds)?;
                self.seconds += seconds;
                self.steps
                    .push(format!("wait notify {} {}t", event.trim(), ticks(seconds)));
            }
            "shot" => {
                if rest.is_empty()
                    || !rest
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))
                {
                    return Err("shot <name> takes letters, digits, _ and -".into());
                }
                self.window = true;
                self.shots.push(rest.to_owned());
                self.steps
                    .push(format!("screenshot {}", shot_name(&self.name, rest)));
            }
            "expect" => self.expects.push(Expect::parse(rest)?),
            _ if line.contains(';') => return Err("one command per line".into()),
            _ => self.steps.push(line.to_owned()),
        }
        Ok(())
    }

    fn wait(&mut self, mut ticks: u32) {
        while ticks > 0 {
            let chunk = ticks.min(WAIT_CHUNK_TICKS);
            self.steps.push(format!("wait {chunk}t"));
            ticks -= chunk;
        }
    }

    fn commands(&self) -> String {
        let mut commands = vec!["wait spawn".to_owned()];
        if self.window {
            commands.push("skipvideo".to_owned());
        }
        commands.extend(self.steps.iter().cloned());
        commands.push(format!("mark {FINISHED}"));
        commands.push("finish_run".to_owned());
        commands.join("; ")
    }

    fn time_limit(&self) -> Duration {
        Duration::from_secs(LOAD_SECONDS + (self.seconds * 4.0) as u64)
    }
}

fn shot_name(scenario: &str, shot: &str) -> String {
    let scenario: String = scenario
        .chars()
        .map(|letter| {
            if letter.is_ascii_alphanumeric() {
                letter
            } else {
                '_'
            }
        })
        .collect();
    format!("probe_{scenario}_{shot}")
}

fn number(text: &str) -> Res<f64> {
    text.trim()
        .trim_end_matches('s')
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && *value >= 0.0)
        .ok_or_else(|| format!("`{text}` is not a number"))
}

fn ticks(seconds: f64) -> u32 {
    (seconds * TICKS_PER_SECOND).round() as u32
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct ScriptError {
    site: String,
    function: String,
    fault: String,
}

#[derive(Default)]
struct Vehicle {
    kind: String,
    last_ms: i64,
    low_health: i64,
}

#[derive(Default)]
struct Track {
    levels: Vec<String>,
    reloads: usize,
    died: Option<i64>,
    events: BTreeMap<String, i64>,
    triggers: BTreeSet<String>,
    fired: BTreeSet<String>,
    volumes: BTreeMap<String, String>,
    starts: Vec<String>,
    errors: BTreeSet<ScriptError>,
    vehicles: BTreeMap<String, Vehicle>,
    missed: Vec<String>,
    path: f64,
    place: Option<[f64; 3]>,
    last_ms: i64,
    most_enemies: usize,
}

impl Track {
    fn read(path: &Path) -> Self {
        let mut track = Self::default();
        let mut enemies = (0, 0);
        for line in fs::read_to_string(path).unwrap_or(String::new()).lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            let [kind, ms, rest @ ..] = fields.as_slice() else {
                continue;
            };
            let Ok(ms) = ms.parse::<i64>() else {
                continue;
            };
            let field = |index: usize| rest.get(index).copied().unwrap_or("");
            match *kind {
                "level" => track.levels.push(field(0).to_owned()),
                "reload" => track.reloads += 1,
                _ if track.reloads > 0 => {}
                "notify" => {
                    track.events.entry(field(0).to_owned()).or_insert(ms);
                }
                "trigger" => {
                    track.fired.insert(field(0).to_owned());
                    for name in [field(2), field(3)] {
                        if !name.is_empty() {
                            track.triggers.insert(name.to_owned());
                        }
                    }
                }
                "volume" => {
                    let name = [field(3), field(2)]
                        .into_iter()
                        .find(|name| !name.is_empty())
                        .unwrap_or_else(|| field(1));
                    track
                        .volumes
                        .insert(field(0).to_owned(), format!("{name} at {}", field(4)));
                }
                "start" => track.starts.push(field(0).to_owned()),
                "missed" => track.missed.push(field(0).to_owned()),
                "error" => {
                    track.errors.insert(ScriptError {
                        site: field(0).to_owned(),
                        function: field(1).to_owned(),
                        fault: field(2).to_owned(),
                    });
                }
                "player" => {
                    if let Some(place) = place(field(0)) {
                        if let Some(last) = track.place {
                            track.path += distance(last, place);
                        }
                        track.place = Some(place);
                    }
                    if field(1) == "0" {
                        track.died.get_or_insert(ms);
                    }
                }
                "vehicle" => {
                    let health = field(3).parse().unwrap_or(0);
                    let vehicle = track
                        .vehicles
                        .entry(field(0).to_owned())
                        .or_insert_with(|| Vehicle {
                            kind: field(1).to_owned(),
                            last_ms: ms,
                            low_health: health,
                        });
                    vehicle.last_ms = ms;
                    vehicle.low_health = vehicle.low_health.min(health);
                }
                "actor" if field(1) == "axis" => {
                    enemies = if enemies.0 == ms {
                        (ms, enemies.1 + 1)
                    } else {
                        (ms, 1)
                    };
                    track.most_enemies = track.most_enemies.max(enemies.1);
                }
                _ => {}
            }
            if track.reloads == 0 {
                track.last_ms = track.last_ms.max(ms);
            }
        }
        track
    }

    fn silent(&self) -> Vec<&str> {
        self.volumes
            .iter()
            .filter(|(object, _)| !self.fired.contains(*object))
            .map(|(_, name)| name.as_str())
            .collect()
    }
}

fn place(text: &str) -> Option<[f64; 3]> {
    let mut parts = text.split(' ').map(|part| part.parse::<f64>().ok());
    Some([parts.next()??, parts.next()??, parts.next()??])
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(a, b)| (a - b).powi(2))
        .sum::<f64>()
        .sqrt()
}

struct Check {
    label: String,
    passed: bool,
    detail: String,
}

struct Outcome {
    name: String,
    mission: String,
    checks: Vec<Check>,
    track: Track,
    wall: f64,
}

impl Outcome {
    fn passed(&self) -> bool {
        self.checks.iter().all(|check| check.passed)
    }
}

fn judge(scenario: &Scenario, dir: &Path, exit: &str, wall: f64) -> Outcome {
    let track = Track::read(&dir.join("events.tsv"));
    let output = fs::read(dir.join("output.txt"))
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or(String::new());
    let log = fs::read(dir.join("engine.log"))
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or(String::new());
    let mut checks = Vec::new();
    let mut check = |label: String, passed: bool, detail: String| {
        checks.push(Check {
            label,
            passed,
            detail,
        });
    };
    let first = |needle: &str| {
        output
            .lines()
            .chain(log.lines())
            .find(|line| line.contains(needle))
            .map(|line| line.trim().chars().take(240).collect::<String>())
    };
    check(
        "mission loads and spawns the player".into(),
        track.place.is_some(),
        first(" failed: ")
            .or_else(|| first("refused"))
            .or_else(|| first("timed out"))
            .unwrap_or(String::new()),
    );
    check(
        "all steps run and the game closes".into(),
        exit == "exit 0" && output.contains(FINISHED),
        exit.to_owned(),
    );
    let crash = first("panicked at")
        .or_else(|| first("GSC execution failed"))
        .or_else(|| first("gsc: fault"));
    check(
        "no crash".into(),
        crash.is_none(),
        crash.unwrap_or(String::new()),
    );
    if !scenario.may_fail {
        let failed = track.events.get("missionfailed");
        check(
            "mission not failed".into(),
            failed.is_none(),
            failed.map(|ms| at(*ms)).unwrap_or(String::new()),
        );
        check(
            "player stays alive".into(),
            track.died.is_none(),
            track.died.map(at).unwrap_or(String::new()),
        );
    }
    for missed in &track.missed {
        check(
            format!("until {missed}"),
            false,
            "did not happen in time".into(),
        );
    }
    for expect in &scenario.expects {
        let (passed, detail) = expected(expect, &track, &output, &log);
        check(expect.label(), passed, detail);
    }
    Outcome {
        name: scenario.name.clone(),
        mission: scenario.mission.clone(),
        checks,
        track,
        wall,
    }
}

fn at(ms: i64) -> String {
    format!("at {:.1} s", ms as f64 / 1000.0)
}

fn expected(expect: &Expect, track: &Track, output: &str, log: &str) -> (bool, String) {
    match expect {
        Expect::Event(name, by) => match track.events.get(name) {
            Some(ms) => (by.is_none_or(|by| *ms as f64 <= by * 1000.0), at(*ms)),
            None => (false, "never happened".into()),
        },
        Expect::NoEvent(name) => match track.events.get(name) {
            Some(ms) => (false, at(*ms)),
            None => (true, String::new()),
        },
        Expect::Trigger(name) => (track.triggers.contains(name), String::new()),
        Expect::Vehicle(kind) => {
            let count = track
                .vehicles
                .values()
                .filter(|vehicle| vehicle.kind.contains(kind))
                .count();
            (count > 0, format!("{count} seen"))
        }
        Expect::Destroyed(kind) => {
            let gone = track.vehicles.values().any(|vehicle| {
                vehicle.kind.contains(kind) && vehicle.last_ms + 1500 < track.last_ms
            });
            (gone, String::new())
        }
        Expect::Moved(units) => (track.path >= *units, format!("{:.0} units", track.path)),
        Expect::Log(text) => (output.contains(text) || log.contains(text), String::new()),
        Expect::NoLog(text) => (!output.contains(text) && !log.contains(text), String::new()),
        Expect::NextMission(name) => (
            track.levels.iter().skip(1).any(|level| level == name),
            track.levels.join(" -> "),
        ),
        Expect::Errors(most) => (
            track.errors.len() <= *most,
            format!("{} found", track.errors.len()),
        ),
    }
}

struct Options {
    bin: PathBuf,
    out: PathBuf,
    against: Option<PathBuf>,
    jobs: usize,
    window: bool,
    starts: bool,
    seconds: f64,
    names: Vec<String>,
}

impl Options {
    fn parse(root: &Path, args: &[String]) -> Res<Self> {
        let exe = format!("target/play/iw4l{}", std::env::consts::EXE_SUFFIX);
        let mut options = Self {
            bin: root.join(exe),
            out: PathBuf::new(),
            against: None,
            jobs: 2,
            window: false,
            starts: false,
            seconds: 30.0,
            names: Vec::new(),
        };
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let mut value = || {
                args.next()
                    .cloned()
                    .ok_or_else(|| format!("{arg}: missing value"))
            };
            match arg.as_str() {
                "--bin" => options.bin = absolute(&value()?)?,
                "--out" => options.out = absolute(&value()?)?,
                "--against" => options.against = Some(absolute(&value()?)?),
                "--jobs" => options.jobs = (number(&value()?)? as usize).clamp(1, 8),
                "--seconds" => options.seconds = number(&value()?)?,
                "--window" => options.window = true,
                "--starts" => options.starts = true,
                flag if flag.starts_with("--") => return Err(format!("{flag}: unknown\n{USAGE}")),
                name => options.names.push(name.to_owned()),
            }
        }
        if options.out.as_os_str().is_empty() {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|error| error.to_string())?
                .as_secs();
            options.out = root.join(format!("target/probe/{stamp}"));
        }
        Ok(options)
    }
}

fn absolute(path: &str) -> Res<PathBuf> {
    std::path::absolute(path).map_err(|error| format!("{path}: {error}"))
}

pub fn run_cli(root: &Path, args: &[String]) -> Res<()> {
    let Some((verb, rest)) = args.split_first() else {
        return Err(USAGE.into());
    };
    match verb.as_str() {
        "run" => {
            let options = Options::parse(root, rest)?;
            let mut scenarios = Vec::new();
            for name in &options.names {
                read_scenarios(Path::new(name), &mut scenarios)?;
            }
            if scenarios.is_empty() {
                return Err(USAGE.into());
            }
            if options.window {
                for scenario in &mut scenarios {
                    scenario.window = true;
                }
            }
            let outcomes = play_all(root, &options, scenarios)?;
            finish(&options, &outcomes, false)
        }
        "survey" => {
            let options = Options::parse(root, rest)?;
            let missions = missions(&options.names);
            let first: Vec<Scenario> = missions
                .iter()
                .map(|mission| survey_scenario(mission, None, &options))
                .collect();
            let mut outcomes = play_all(root, &options, first)?;
            if options.starts {
                let sections: Vec<Scenario> = outcomes
                    .iter()
                    .flat_map(|outcome| {
                        let mission = outcome.mission.clone();
                        let options = &options;
                        outcome
                            .track
                            .starts
                            .iter()
                            .filter(|start| *start != "no_game" && *start != "default")
                            .map(move |start| survey_scenario(&mission, Some(start), options))
                    })
                    .collect();
                outcomes.extend(play_all(root, &options, sections)?);
            }
            finish(&options, &outcomes, true)
        }
        "compare" => match rest {
            [before, after] => {
                let text = compare(&absolute(before)?, &absolute(after)?)?;
                print!("{text}");
                Ok(())
            }
            _ => Err(USAGE.into()),
        },
        _ => Err(USAGE.into()),
    }
}

fn read_scenarios(path: &Path, out: &mut Vec<Scenario>) -> Res<()> {
    if !path.is_dir() {
        out.push(Scenario::read(path)?);
        return Ok(());
    }
    let mut files: Vec<PathBuf> = fs::read_dir(path)
        .map_err(|error| format!("{}: {error}", path.display()))?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "probe")
        })
        .collect();
    files.sort();
    for file in files {
        out.push(Scenario::read(&file)?);
    }
    Ok(())
}

fn missions(names: &[String]) -> Vec<String> {
    let mut missions = Vec::new();
    let names = if names.is_empty() {
        &["campaign".to_owned()][..]
    } else {
        names
    };
    for name in names.iter().flat_map(|names| names.split(',')) {
        match name {
            "campaign" => missions.extend(CAMPAIGN.iter().map(|name| (*name).to_owned())),
            "specops" => missions.extend(SPEC_OPS.iter().map(|name| (*name).to_owned())),
            name => missions.push(name.trim_start_matches("iw4:").to_owned()),
        }
    }
    missions
}

fn survey_scenario(mission: &str, start: Option<&str>, options: &Options) -> Scenario {
    let mission = mission.trim_start_matches("iw4:");
    let mut scenario = Scenario {
        name: match start {
            Some(start) => format!("{mission}.{start}"),
            None => mission.to_owned(),
        },
        mission: format!("iw4:{mission}"),
        start: start.map(str::to_owned),
        window: options.window,
        steps: vec!["god".to_owned()],
        seconds: options.seconds,
        ..Scenario::default()
    };
    scenario.wait(ticks(options.seconds));
    scenario
}

struct Run {
    scenario: Scenario,
    dir: PathBuf,
    child: Child,
    started: Instant,
}

fn play_all(root: &Path, options: &Options, scenarios: Vec<Scenario>) -> Res<Vec<Outcome>> {
    if !options.bin.is_file() {
        return Err(format!("{}: build the game first", options.bin.display()));
    }
    let mut names = BTreeSet::new();
    for scenario in &scenarios {
        if !names.insert(scenario.name.clone()) {
            return Err(format!("two scenarios are named {}", scenario.name));
        }
    }
    let total = scenarios.len();
    let mut waiting: std::collections::VecDeque<Scenario> = scenarios.into();
    let mut running: Vec<Run> = Vec::new();
    let mut outcomes = Vec::new();
    while !waiting.is_empty() || !running.is_empty() {
        while running.len() < options.jobs
            && !running.iter().any(|run| run.scenario.window)
            && waiting
                .front()
                .is_some_and(|next| !next.window || running.is_empty())
        {
            if let Some(scenario) = waiting.pop_front() {
                match launch(root, options, scenario) {
                    Ok(run) => running.push(run),
                    Err(error) => {
                        stop(&mut running);
                        return Err(error);
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(250));
        let mut index = 0;
        while index < running.len() {
            let run = &mut running[index];
            let wall = run.started.elapsed();
            let exit = match run.child.try_wait() {
                Ok(Some(status)) => Some(match status.code() {
                    Some(code) => format!("exit {code}"),
                    None => "killed".to_owned(),
                }),
                Ok(None) if wall > run.scenario.time_limit() => {
                    let _ = run.child.kill();
                    let _ = run.child.wait();
                    Some(format!("stopped after {} s", wall.as_secs()))
                }
                Ok(None) if back_in_menu(&run.dir) => {
                    let _ = run.child.kill();
                    let _ = run.child.wait();
                    Some("the game went back to the menu".to_owned())
                }
                Ok(None) => None,
                Err(error) => Some(error.to_string()),
            };
            let Some(exit) = exit else {
                index += 1;
                continue;
            };
            let run = running.remove(index);
            collect_shots(options, &run);
            let outcome = judge(&run.scenario, &run.dir, &exit, wall.as_secs_f64());
            println!(
                "[{}/{total}] {} {} ({:.0} s of mission in {:.0} s, {} script errors)",
                outcomes.len() + 1,
                if outcome.passed() { "ok    " } else { "FAILED" },
                outcome.name,
                outcome.track.last_ms as f64 / 1000.0,
                outcome.wall,
                outcome.track.errors.len()
            );
            for check in outcome.checks.iter().filter(|check| !check.passed) {
                println!("         {}: {}", check.label, check.detail);
            }
            outcomes.push(outcome);
        }
    }
    outcomes.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(outcomes)
}

fn back_in_menu(dir: &Path) -> bool {
    fs::read(dir.join("output.txt"))
        .is_ok_and(|bytes| String::from_utf8_lossy(&bytes).contains("lifecycle: menu_interactive"))
}

fn stop(running: &mut Vec<Run>) {
    for run in running {
        let _ = run.child.kill();
        let _ = run.child.wait();
    }
}

fn launch(root: &Path, options: &Options, scenario: Scenario) -> Res<Run> {
    let dir = options.out.join(&scenario.name);
    fs::create_dir_all(&dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    let settings = dir.join("settings.cfg");
    fs::write(
        &settings,
        "resolution=1280x720\nfullscreen=false\nvsync=false\n",
    )
    .map_err(|error| error.to_string())?;
    let output = fs::File::create(dir.join("output.txt")).map_err(|error| error.to_string())?;
    let errors = output.try_clone().map_err(|error| error.to_string())?;
    let mut command = Command::new(&options.bin);
    command
        .current_dir(root)
        .args(["map", &scenario.mission, "--cmds", &scenario.commands()])
        .env("IW4L_PROBE", dir.join("events.tsv"))
        .env("IW4L_LOG", dir.join("engine.log"))
        .env("IW4L_SETTINGS_PATH", &settings)
        .env("IW4L_ACCOUNT_PATH", dir.join("account.dat"))
        .env("IW4L_PROFILE_PATH", dir.join("profile.cfg"))
        .env("IW4L_PERF", "0")
        .env("IW4L_BENCH", "0")
        .stdin(Stdio::null())
        .stdout(output)
        .stderr(errors);
    if !scenario.window {
        command.env("IW4L_HEADLESS", "1").env("IW4L_FAST_TICK", "1");
    }
    if let Some(start) = &scenario.start {
        command.env("IW4L_SCRIPT_DVARS", format!("set start {start}"));
    }
    if let Some(games) = crate::dotenv::Env::load(root)?.get("IW4L_GAMES") {
        command.env("IW4L_GAMES", games);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const BELOW_NORMAL_PRIORITY: u32 = 0x4000;
        command.creation_flags(BELOW_NORMAL_PRIORITY);
    }
    let child = command
        .spawn()
        .map_err(|error| format!("start {}: {error}", options.bin.display()))?;
    Ok(Run {
        scenario,
        dir,
        child,
        started: Instant::now(),
    })
}

fn collect_shots(options: &Options, run: &Run) {
    let Some(folder) = options.bin.parent() else {
        return;
    };
    let folder = folder.join("iw4l-artifacts/screenshots");
    for shot in &run.scenario.shots {
        let taken = folder.join(format!("{}.png", shot_name(&run.scenario.name, shot)));
        if fs::copy(&taken, run.dir.join(format!("{shot}.png"))).is_ok() {
            let _ = fs::remove_file(&taken);
        }
    }
}

fn finish(options: &Options, outcomes: &[Outcome], survey: bool) -> Res<()> {
    let mut results = String::new();
    for outcome in outcomes {
        for check in &outcome.checks {
            let _ = writeln!(
                results,
                "check\t{}\t{}\t{}",
                outcome.name,
                check.label,
                if check.passed { "ok" } else { "failed" }
            );
        }
        for error in &outcome.track.errors {
            let _ = writeln!(
                results,
                "error\t{}\t{}\t{}\t{}",
                outcome.name, error.site, error.function, error.fault
            );
        }
    }
    let write = |name: &str, text: &str| {
        let path = options.out.join(name);
        fs::write(&path, text).map_err(|error| format!("{}: {error}", path.display()))
    };
    write(RESULTS, &results)?;
    write("report.md", &report(outcomes))?;
    let failed = outcomes.iter().filter(|outcome| !outcome.passed()).count();
    println!(
        "{} of {} passed. Report: {}",
        outcomes.len() - failed,
        outcomes.len(),
        options.out.join("report.md").display()
    );
    if let Some(before) = &options.against {
        let text = compare(before, &options.out)?;
        write("compare.md", &text)?;
        print!("{text}");
    }
    if failed > 0 && !survey {
        return Err(format!("{failed} failed"));
    }
    Ok(())
}

fn report(outcomes: &[Outcome]) -> String {
    let mut text = String::from(
        "# Probe report\n\n| run | result | mission time | script errors | triggers fired | most enemies |\n|---|---|---|---|---|---|\n",
    );
    for outcome in outcomes {
        let track = &outcome.track;
        let _ = writeln!(
            text,
            "| {} | {} | {:.0} s | {} | {} of {} | {} |",
            outcome.name,
            if outcome.passed() { "ok" } else { "**failed**" },
            track.last_ms as f64 / 1000.0,
            track.errors.len(),
            track.volumes.len() - track.silent().len(),
            track.volumes.len(),
            track.most_enemies
        );
    }
    let mut faults: BTreeMap<&str, (BTreeSet<&str>, BTreeSet<&str>)> = BTreeMap::new();
    for outcome in outcomes {
        for error in &outcome.track.errors {
            let row = faults.entry(&error.fault).or_default();
            row.0.insert(&outcome.mission);
            row.1.insert(&error.site);
        }
    }
    let mut faults: Vec<_> = faults.into_iter().collect();
    faults.sort_by_key(|(fault, (missions, sites))| {
        (
            std::cmp::Reverse(missions.len()),
            std::cmp::Reverse(sites.len()),
            *fault,
        )
    });
    let _ = writeln!(
        text,
        "\n## Script errors, most widespread first\n\n| missions | places | error | example |\n|---|---|---|---|"
    );
    for (fault, (missions, sites)) in &faults {
        let _ = writeln!(
            text,
            "| {} | {} | {} | {} |",
            missions.len(),
            sites.len(),
            fault.replace('|', "/"),
            sites.first().copied().unwrap_or("")
        );
    }
    for outcome in outcomes {
        let track = &outcome.track;
        let _ = writeln!(text, "\n## {}\n", outcome.name);
        for check in &outcome.checks {
            let _ = writeln!(
                text,
                "- {} {}{}",
                if check.passed { "ok:" } else { "**FAILED**:" },
                check.label,
                if check.detail.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", check.detail)
                }
            );
        }
        for error in &track.errors {
            let _ = writeln!(
                text,
                "- script error: {} in {} at {}",
                error.fault, error.function, error.site
            );
        }
        let silent = track.silent();
        if !silent.is_empty() {
            let _ = writeln!(
                text,
                "\n{} triggers never fired: {}",
                silent.len(),
                silent.join("; ")
            );
        }
    }
    text
}

type Results = (BTreeMap<String, bool>, BTreeSet<String>, BTreeSet<String>);

fn results(dir: &Path) -> Res<Results> {
    let path = dir.join(RESULTS);
    let text = fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    let (mut checks, mut errors, mut runs) = (BTreeMap::new(), BTreeSet::new(), BTreeSet::new());
    for line in text.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        match fields.as_slice() {
            ["check", run, label, state] => {
                runs.insert((*run).to_owned());
                checks.insert(format!("{run}: {label}"), *state == "ok");
            }
            ["error", run, site, function, fault] => {
                errors.insert(format!("{run}: {fault} in {function} at {site}"));
            }
            _ => {}
        }
    }
    Ok((checks, errors, runs))
}

fn compare(before: &Path, after: &Path) -> Res<String> {
    let (old_checks, old_errors, old_runs) = results(before)?;
    let (new_checks, new_errors, new_runs) = results(after)?;
    let shared = |line: &String| {
        line.split_once(": ")
            .is_some_and(|(run, _)| old_runs.contains(run) && new_runs.contains(run))
    };
    let broken: Vec<&String> = new_checks
        .iter()
        .filter(|(label, passed)| {
            !**passed && shared(label) && old_checks.get(*label).copied().unwrap_or(true)
        })
        .map(|(label, _)| label)
        .collect();
    let repaired: Vec<&String> = old_checks
        .iter()
        .filter(|(label, passed)| {
            !**passed && shared(label) && new_checks.get(*label).copied().unwrap_or(true)
        })
        .map(|(label, _)| label)
        .collect();
    let added: Vec<&String> = new_errors
        .difference(&old_errors)
        .filter(|line| shared(line))
        .collect();
    let gone: Vec<&String> = old_errors
        .difference(&new_errors)
        .filter(|line| shared(line))
        .collect();
    let mut text = String::from("# Before and after\n");
    for (title, lines) in [
        ("Broken since", broken),
        ("Repaired", repaired),
        ("New script errors", added),
        ("Script errors gone", gone),
    ] {
        let _ = writeln!(text, "\n## {title}: {}\n", lines.len());
        for line in lines {
            let _ = writeln!(text, "- {line}");
        }
    }
    Ok(text)
}
