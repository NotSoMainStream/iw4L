use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::runtime::{AuthorityWorld, ServerTickData};

const STEP_STACK_BYTES: usize = 8 * 1024 * 1024;

type StepResult = Result<ServerTickData, sim::script::Fault>;

#[derive(Default)]
pub struct AuthoritySlot {
    home: Option<Box<AuthorityWorld>>,
    away: Option<Away>,
    thread: Option<StepThread>,
    step_time: Duration,
    frame_time: Duration,
}

struct Away {
    before: StepView,
    saved: Option<(sim::AccountId, u64)>,
    landing: OnceLock<Landing>,
}

struct StepView {
    slow_motion: Option<sim::ScriptSlowMotion>,
    campaign_reload: Option<sim::CampaignReloadRequest>,
    cinematic: Option<sim::ScriptCinematic>,
    profile: sim::LocalPlayerProfile,
    account: Option<sim::AccountSnapshot>,
    clients: Vec<sim::ClientId>,
}

struct Departure {
    world: Box<AuthorityWorld>,
    tick: sim::Tick,
    input: sim::TickInput,
}

struct Landing {
    world: Box<AuthorityWorld>,
    result: StepResult,
    step_time: Duration,
}

struct StepThread {
    departures: Sender<Departure>,
    landings: Mutex<Receiver<Landing>>,
}

impl StepThread {
    fn spawn() -> std::io::Result<Self> {
        let (departures, work) = channel::<Departure>();
        let (done, landings) = channel();
        std::thread::Builder::new()
            .name("iw4l sim".into())
            .stack_size(STEP_STACK_BYTES)
            .spawn(move || {
                while let Ok(departure) = work.recv() {
                    let _span = perf::span!("StepAhead", "iw4l.sim");
                    if done.send(step(departure)).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            departures,
            landings: Mutex::new(landings),
        })
    }

    fn receive(&self) -> Landing {
        self.landings
            .lock()
            .expect("simulation landing lock")
            .recv()
            .expect("the simulation thread stopped")
    }
}

fn step(departure: Departure) -> Landing {
    let Departure {
        mut world,
        tick,
        input,
    } = departure;
    let started = Instant::now();
    let result = sim::try_step(&mut world.0, tick, &input, crate::AUTHORITY_MS);
    Landing {
        world,
        result,
        step_time: started.elapsed(),
    }
}

impl StepView {
    fn of(world: &sim::SimWorld, account: Option<sim::AccountId>) -> Self {
        Self {
            slow_motion: world.slow_motion(),
            campaign_reload: world.campaign_reload_request(),
            cinematic: world.cinematic(),
            profile: world.local_player_profile(),
            account: account.and_then(|id| world.persistent_data().snapshot(id)),
            clients: client_ids(world),
        }
    }
}

fn client_ids(world: &sim::SimWorld) -> Vec<sim::ClientId> {
    world
        .clients_scoreboard()
        .into_iter()
        .map(|(id, _)| id)
        .collect()
}

impl AuthoritySlot {
    pub fn is_some(&self) -> bool {
        self.home.is_some() || self.away.is_some()
    }

    pub fn is_away(&self) -> bool {
        self.away.is_some()
    }

    pub fn as_ref(&self) -> Option<&AuthorityWorld> {
        match &self.away {
            Some(away) => Some(&self.wait(away).world),
            None => self.home.as_deref(),
        }
    }

    pub fn as_mut(&mut self) -> Option<&mut AuthorityWorld> {
        if let Some(away) = &self.away {
            self.wait(away);
        }
        match &mut self.away {
            Some(away) => away.landing.get_mut().map(|landing| &mut *landing.world),
            None => self.home.as_deref_mut(),
        }
    }

    pub fn take(&mut self) -> Option<AuthorityWorld> {
        let _ = self.land();
        self.home.take().map(|world| *world)
    }

    pub fn replace(&mut self, world: AuthorityWorld) -> Option<AuthorityWorld> {
        let previous = self.take();
        self.home = Some(Box::new(world));
        self.step_time = Duration::ZERO;
        previous
    }

    pub fn has_playable_world(&self) -> bool {
        self.is_away()
            || self
                .home
                .as_ref()
                .is_some_and(|world| world.0.clip_brush_count() > 0)
    }

    pub fn slow_motion(&self) -> Option<sim::ScriptSlowMotion> {
        self.view(sim::SimWorld::slow_motion, |view| view.slow_motion)?
    }

    pub fn campaign_reload_request(&self) -> Option<sim::CampaignReloadRequest> {
        self.view(sim::SimWorld::campaign_reload_request, |view| {
            view.campaign_reload
        })?
    }

    pub fn cinematic(&self) -> Option<sim::ScriptCinematic> {
        self.view(sim::SimWorld::cinematic, |view| view.cinematic.clone())?
    }

    pub fn local_player_profile(&self) -> Option<sim::LocalPlayerProfile> {
        self.view(sim::SimWorld::local_player_profile, |view| view.profile)
    }

    pub fn account(&self, id: sim::AccountId) -> Option<sim::AccountSnapshot> {
        self.view(
            |world| world.persistent_data().snapshot(id),
            |view| view.account.clone().filter(|saved| saved.account == id),
        )?
    }

    pub fn clients(&self) -> Vec<sim::ClientId> {
        self.view(client_ids, |view| view.clients.clone())
            .unwrap_or_else(Vec::new)
    }

    pub fn acknowledge_saved(&mut self, account: sim::AccountId, revision: u64) {
        match &mut self.away {
            Some(away) if away.landing.get().is_none() => away.saved = Some((account, revision)),
            _ => {
                if let Some(world) = self.as_mut() {
                    world
                        .0
                        .persistent_data_mut()
                        .acknowledge_saved(account, revision);
                }
            }
        }
    }

    pub(crate) fn should_depart(&mut self, until_due: Duration, frame: Duration) -> bool {
        self.frame_time = (self.frame_time * 3 + frame) / 4;
        if self.is_away() || self.home.is_none() || self.frame_time.is_zero() {
            return false;
        }
        let frame = self.frame_time.as_secs_f64();
        let frames = (until_due.as_secs_f64() / frame).ceil().max(1.0);
        (frames - 1.0) * frame < self.step_time.as_secs_f64()
    }

    pub(crate) fn step(&mut self, tick: sim::Tick, input: sim::TickInput) -> Option<StepResult> {
        let world = self.home.take()?;
        Some(self.settle(step(Departure { world, tick, input })))
    }

    pub(crate) fn depart(
        &mut self,
        tick: sim::Tick,
        input: sim::TickInput,
        account: Option<sim::AccountId>,
    ) {
        let Some(world) = self.home.take() else {
            return;
        };
        let before = StepView::of(&world.0, account);
        let landing = OnceLock::new();
        let departure = Departure { world, tick, input };
        if self.thread.is_none() {
            self.thread = StepThread::spawn()
                .inspect_err(|error| diag::warn!(Sim, "no simulation thread: {error}"))
                .ok();
        }
        match &self.thread {
            Some(thread) => thread
                .departures
                .send(departure)
                .expect("the simulation thread stopped"),
            None => {
                let _ = landing.set(step(departure));
            }
        }
        self.away = Some(Away {
            before,
            saved: None,
            landing,
        });
    }

    pub(crate) fn land(&mut self) -> Option<StepResult> {
        let away = self.away.take()?;
        self.wait(&away);
        let landing = away.landing.into_inner()?;
        let result = self.settle(landing);
        if let Some((account, revision)) = away.saved {
            self.acknowledge_saved(account, revision);
        }
        Some(result)
    }

    fn settle(&mut self, landing: Landing) -> StepResult {
        self.step_time = landing.step_time.max(self.step_time * 7 / 8);
        self.home = Some(landing.world);
        landing.result
    }

    fn wait<'a>(&self, away: &'a Away) -> &'a Landing {
        away.landing.get_or_init(|| {
            self.thread
                .as_ref()
                .expect("a departed world has a thread")
                .receive()
        })
    }

    fn view<T>(
        &self,
        live: impl FnOnce(&sim::SimWorld) -> T,
        before: impl FnOnce(&StepView) -> T,
    ) -> Option<T> {
        match &self.away {
            Some(away) => Some(match away.landing.get() {
                Some(landing) => live(&landing.world.0),
                None => before(&away.before),
            }),
            None => self.home.as_ref().map(|world| live(&world.0)),
        }
    }
}
