use super::runtime::{AuthorityWorld, ServerTickData};

type StepResult = Result<ServerTickData, sim::script::Fault>;

#[derive(Default)]
pub struct AuthoritySlot {
    home: Option<Box<AuthorityWorld>>,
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
        self.home.is_some()
    }

    pub fn as_ref(&self) -> Option<&AuthorityWorld> {
        self.home.as_deref()
    }

    pub fn as_mut(&mut self) -> Option<&mut AuthorityWorld> {
        self.home.as_deref_mut()
    }

    pub fn take(&mut self) -> Option<AuthorityWorld> {
        self.home.take().map(|world| *world)
    }

    pub fn replace(&mut self, world: AuthorityWorld) -> Option<AuthorityWorld> {
        let previous = self.take();
        self.home = Some(Box::new(world));
        previous
    }

    pub fn has_playable_world(&self) -> bool {
        self.home
            .as_ref()
            .is_some_and(|world| world.0.clip_brush_count() > 0)
    }

    pub fn slow_motion(&self) -> Option<sim::ScriptSlowMotion> {
        self.home.as_ref()?.0.slow_motion()
    }

    pub fn campaign_reload_request(&self) -> Option<sim::CampaignReloadRequest> {
        self.home.as_ref()?.0.campaign_reload_request()
    }

    pub fn cinematic(&self) -> Option<sim::ScriptCinematic> {
        self.home.as_ref()?.0.cinematic()
    }

    pub fn local_player_profile(&self) -> Option<sim::LocalPlayerProfile> {
        Some(self.home.as_ref()?.0.local_player_profile())
    }

    pub fn account(&self, id: sim::AccountId) -> Option<sim::AccountSnapshot> {
        self.home.as_ref()?.0.persistent_data().snapshot(id)
    }

    pub fn clients(&self) -> Vec<sim::ClientId> {
        self.home
            .as_ref()
            .map_or_else(Vec::new, |world| client_ids(&world.0))
    }

    pub fn acknowledge_saved(&mut self, account: sim::AccountId, revision: u64) {
        if let Some(world) = self.as_mut() {
            world
                .0
                .persistent_data_mut()
                .acknowledge_saved(account, revision);
        }
    }

    pub(crate) fn step(&mut self, tick: sim::Tick, input: sim::TickInput) -> Option<StepResult> {
        let world = self.home.as_mut()?;
        Some(sim::try_step(
            &mut world.0,
            tick,
            &input,
            crate::AUTHORITY_MS,
        ))
    }
}
