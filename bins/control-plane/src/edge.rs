//! Edge mode's loop (decision 0086): each team's edge looked at every half minute, on every control plane that runs.
//! A holder or standby that can no longer hold the address is replaced by compare-and-set, once the routers of quiet
//! servers were asked where the choice depends on them, and before any provider is; and each provider is brought to the
//! record under the team's edge lock, so two control planes looking at once agree (`specs/tla/EdgeAddress.tla`).

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};
use tokio::time::{Instant, MissedTickBehavior};
use weft_adapter_fetch::HttpProbe;
use weft_application::{Answers, Brought, Edge, Look, ask_routers};
use weft_domain::{Activity, CloudKind, EdgeAsked, TeamId, Timestamp};
use weft_ports::{Clock, EdgeStore, Ids, Sealer, UptimeProbe};

use crate::autoscaler::EVERY;
use crate::cloud::Cloud;
use crate::edge_again::read_again;
use crate::side_by_side::teams_together;
use crate::state::{AppState, Stores};

/// A team's edge over this control plane's stores.
pub type EdgeOf<'a, S> = Edge<
    'a,
    <S as Stores>::Servers,
    <S as Stores>::Clouds,
    <S as Stores>::Activity,
    dyn Sealer,
    dyn Ids,
    dyn Clock,
>;

impl<S: Stores> AppState<S> {
    /// `team`'s edge (decision 0086).
    pub fn edge<'a>(&'a self, team: &'a TeamId) -> EdgeOf<'a, S> {
        Edge {
            team,
            servers: &*self.servers,
            clouds: &*self.clouds,
            activity: &*self.activity,
            sealer: &*self.sealer,
            ids: &*self.ids,
            clock: &*self.clock,
            published: self.names_published.load(std::sync::atomic::Ordering::Relaxed),
        }
    }

    /// `cloud`'s provider, or that there is none, as whoever looks at an edge there says it.
    pub(crate) fn provider_in(&self, cloud: CloudKind) -> Result<&Cloud, String> {
        self.provider(cloud)
            .ok_or_else(|| format!("this control plane reaches no {} account", cloud.as_str()))
    }
}

/// What one look came to: whose edge it was, or no team's where the store itself could not be read, with what it wrote in
/// that team's activity log or why it could not look.
pub(crate) type Looked = (Option<TeamId>, Result<Vec<Activity>, String>);

/// The first half of a look at every team's edge: what each wrote in its activity log, or why it could not look. It
/// asks no provider, so none can keep a team waiting, and one team's failure never keeps the others from their look. The
/// teams whose servers can be chosen from the store alone come first. Then the routers of the others' quiet servers are
/// asked through `probe`, side by side, and each team's servers are chosen as its own have answered. `chosen` is told
/// once the first are chosen, and again of each change after that, so the provider half waits for no router either.
/// The control plane started at `started`.
async fn choose_every_team<S: Stores, U: UptimeProbe>(
    state: &AppState<S>,
    probe: &U,
    started: Timestamp,
    chosen: impl Fn(),
) -> Vec<Looked> {
    let edges = match state.servers.edges().await {
        Ok(edges) => edges,
        Err(error) => {
            chosen();
            return vec![(None, Err(error.to_string()))];
        }
    };
    let (mut done, mut asking) = (Vec::with_capacity(edges.len()), Vec::new());
    for edge in edges {
        match state.edge(&edge.team).look(started).await {
            Ok(Some(look)) if look.asks() => asking.push(look),
            Ok(Some(look)) => done.push(choose_by(state, &look, Answers::new()).await),
            Ok(None) => done.push((Some(edge.team), Ok(Vec::new()))),
            Err(error) => done.push((Some(edge.team), Err(error.to_string()))),
        }
    }
    chosen();
    let chosen = &chosen;
    let asked = ask_routers(probe, &asking, |look, answers| async move {
        let looked = choose_by(state, look, answers).await;
        if looked.1.as_ref().is_ok_and(|told| !told.is_empty()) {
            chosen();
        }
        looked
    });
    done.extend(asked.await);
    done
}

/// One team's servers chosen by what `look` read and its routers' `answers`. A team whose holder or standby changed is
/// announced: its servers' routing tables say who passes its requests, and its names point back at its servers while no
/// server holds the address.
async fn choose_by<S: Stores>(state: &AppState<S>, look: &Look, answers: Answers) -> Looked {
    let told = state.edge(look.team()).choose(look, &answers).await.map_err(|e| e.to_string());
    if told.as_ref().is_ok_and(|told| !told.is_empty()) {
        state.changes.announce(Some(look.team())).await;
    }
    (Some(look.team().clone()), told)
}

/// How many teams' addresses are seen to at once: each look holds one of the locks this control plane may hold until its
/// provider answers, and those are few (`weft_adapter_postgres`'s `Shares`, decision 0244).
#[derive(Debug, Clone)]
pub(crate) struct EdgePlaces {
    /// Of one cloud, so that one that hangs leaves places for the others, where there are places for all of them.
    each: usize,
    /// Those of each cloud, taken by the loop's looks and by the reads after a move (`edge_again`) alike.
    of: [(CloudKind, Arc<Semaphore>); CloudKind::ALL.len()],
    /// Of every cloud together, so that however slow all of them are, some locks are left for what people ask.
    all: Arc<Semaphore>,
}

impl EdgePlaces {
    /// Nine of sixteen locks, and the same part of fewer: never the last one, and one look at least.
    pub(crate) fn among(locks: u32) -> Self {
        let all = usize::try_from(locks).unwrap_or(usize::MAX).saturating_mul(9) / 16;
        let all = all.clamp(1, 9);
        let each = (all / CloudKind::ALL.len()).max(1);
        let of = CloudKind::ALL.map(|cloud| (cloud, Arc::new(Semaphore::new(each))));
        Self { each, of, all: Arc::new(Semaphore::new(all)) }
    }

    /// How many looks in one cloud are taken at once.
    pub(crate) const fn each(&self) -> usize {
        self.each
    }

    /// A place for one look in `cloud`, held until it is dropped: the cloud's own first, then everyone's.
    pub(crate) async fn take(&self, cloud: CloudKind) -> Result<Vec<OwnedSemaphorePermit>, String> {
        let its = self.of.iter().filter(|(of, _)| *of == cloud).map(|(_, its)| its);
        let mut held = Vec::with_capacity(2);
        for places in its.chain([&self.all]) {
            held.push(Arc::clone(places).acquire_owned().await.map_err(|closed| closed.to_string())?);
        }
        Ok(held)
    }

    /// How many more looks may be taken now.
    #[cfg(test)]
    pub(crate) fn free(&self) -> usize {
        self.all.available_permits()
    }
}

impl Default for EdgePlaces {
    fn default() -> Self {
        Self::among(16)
    }
}

/// The other half, for the teams whose address is in `cloud`: the provider brought to each record, then asked of every
/// address that was asked of it and that no edge holds (`Edge::settle`). What each wrote in its team's activity log, or
/// why it could not. A few teams at once (`EdgePlaces`), so one whose account is slow to answer for keeps the others from no look.
/// `moving` is told of each team whose move the provider said yes to, at once. A team whose routing tables now say
/// another server of the address is announced: its servers fetch them.
async fn bring_every_team_in<S: Stores>(
    state: &AppState<S>,
    cloud: CloudKind,
    moving: &UnboundedSender<TeamId>,
) -> Vec<Looked> {
    let edges = match state.servers.edges().await {
        Ok(edges) => edges,
        Err(error) => return vec![(None, Err(error.to_string()))],
    };
    let teams = edges.into_iter().filter(|edge| edge.cloud == cloud).map(|edge| edge.team).collect();
    let brought = teams_together(state.database.edge_places.each, teams, |team| {
        let (state, moving) = (state.clone(), moving.clone());
        async move {
            let place = state.database.edge_places.take(cloud).await?;
            let brought = state.edge(&team).bring_provider(state.provider_in(cloud)?).await;
            drop(place);
            let Brought { changed, moving: moves, told } = brought;
            if moves {
                // Nobody listens where one look is taken by itself (`edge_every_team`).
                let _ = moving.send(team.clone());
            }
            if changed {
                state.changes.announce(Some(&team)).await;
            }
            told.map(|told| told.into_iter().collect()).map_err(|e| e.to_string())
        }
    });
    let mut done: Vec<Looked> = brought.await.into_iter().map(|(team, told)| (Some(team), told)).collect();
    match state.servers.addresses_asked().await {
        Ok(mut asked) => {
            asked.retain(|asked| asked.cloud == cloud);
            done.extend(settle_each(state, asked).await);
        }
        Err(error) => done.push((None, Err(error.to_string()))),
    }
    done
}

/// Each address `asked` of a provider and held by no edge looked at once.
async fn settle_each<S: Stores>(state: &AppState<S>, asked: Vec<EdgeAsked>) -> Vec<Looked> {
    let teams = asked.iter().map(|asked| asked.team.clone()).collect();
    let mut asked = asked.into_iter();
    let settled = teams_together(state.database.edge_places.each, teams, |team| {
        let (state, asked) = (state.clone(), asked.next());
        async move {
            let Some(asked) = &asked else { return Ok(Vec::new()) };
            let _place = state.database.edge_places.take(asked.cloud).await?;
            let Some(provider) = state.provider(asked.cloud) else { return Ok(Vec::new()) };
            let settled = state.edge(&team).settle(provider, asked).await;
            settled.map(|told| told.into_iter().collect()).map_err(|e| e.to_string())
        }
    });
    settled.await.into_iter().map(|(team, told)| (Some(team), told)).collect()
}

/// One look at every team's edge, both halves of it and one cloud after another, for whoever takes the loop's turn
/// itself: what each team wrote in its activity log, and why any could not look. No address is read again after it.
pub async fn edge_every_team<S: Stores, U: UptimeProbe>(
    state: &AppState<S>,
    probe: &U,
    started: Timestamp,
) -> Vec<Looked> {
    let mut done = choose_every_team(state, probe, started, || ()).await;
    let (moving, _) = unbounded_channel();
    for cloud in CloudKind::ALL {
        done.extend(bring_every_team_in(state, cloud, &moving).await);
    }
    done
}

/// Looks at every team's edge every `EVERY` until the process stops, asking quiet servers' routers through `probe` at
/// their own addresses, and saying in its log what changed.
/// Each cloud's
/// provider is asked in a loop of its own, which takes its turn once the servers are chosen: a provider that hangs keeps
/// the addresses it holds where they are, and no other cloud's, and no team's servers from being chosen and announced.
pub async fn run<S: Stores>(state: AppState<S>, probe: HttpProbe) {
    let started = state.clock.now();
    run_every(EVERY, state, probe, started).await;
}

/// `run`, a look every `pause`, for a control plane that started at `started`.
pub(crate) async fn run_every<S: Stores, U: UptimeProbe>(
    pause: Duration,
    state: AppState<S>,
    probe: U,
    started: Timestamp,
) {
    let (chosen, turns) = watch::channel(());
    let [first, second, third] = CloudKind::ALL.map(|cloud| bring(&state, cloud, turns.clone()));
    tokio::join!(choose(&state, &probe, started, pause, &chosen), first, second, third);
}

/// Says what each look changed or why it failed, the team named where it was one's.
pub(crate) fn say(looked: Vec<Looked>) {
    for (whose, outcome) in looked {
        let team = whose.as_ref().map(tracing::field::display);
        match outcome {
            Ok(told) => {
                for Activity { what, why, .. } in told {
                    tracing::info!(team, what, why, "an edge changed");
                }
            }
            Err(error) => tracing::error!(team, %error, "edges were not looked after"),
        }
    }
}

async fn choose<S: Stores, U: UptimeProbe>(
    state: &AppState<S>,
    probe: &U,
    started: Timestamp,
    pause: Duration,
    chosen: &watch::Sender<()>,
) {
    // One look begins `pause` after the last one did, however long that one waited for a router.
    let mut turns = tokio::time::interval_at(Instant::now() + pause, pause);
    turns.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        turns.tick().await;
        say(choose_every_team(state, probe, started, || chosen.send_replace(())).await);
    }
}

/// `cloud`'s own loop, and beside it the reads after each move it asked for, which it never waits for.
async fn bring<S: Stores>(state: &AppState<S>, cloud: CloudKind, mut chosen: watch::Receiver<()>) {
    let (moving, named) = unbounded_channel();
    let looks = async move {
        while chosen.changed().await.is_ok() {
            say(bring_every_team_in(state, cloud, &moving).await);
        }
    };
    tokio::join!(looks, read_again(state, cloud, named));
}

#[cfg(test)]
#[path = "edge_tests.rs"]
mod tests;
