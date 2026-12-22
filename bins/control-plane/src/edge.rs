//! Edge mode's loop (decision 0086): each team's edge looked at every half minute, on every control plane that runs.
//! A holder or standby that can no longer hold the address is replaced by compare-and-set, for every team, before any
//! provider is asked; and each provider is brought to the record under the team's edge lock, so two control planes
//! looking at once agree (`specs/tla/EdgeAddress.tla`).

use std::collections::BTreeMap;
use std::time::Duration;

use tokio::sync::watch;
use weft_application::Edge;
use weft_domain::{Activity, CloudKind, EdgeAsked, TeamId};
use weft_ports::{Clock, EdgeStore, Ids, Sealer};

use crate::autoscaler::EVERY;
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
}

/// The first half of a look at every team's edge: what each wrote in its activity log, or why it could not look. It
/// asks no provider, so none can keep a team waiting, and one team's failure never keeps the others from their look. A
/// team whose holder or standby changed is announced: its servers' routing tables say who passes its requests, and its
/// names point back at its servers while no server holds the address.
async fn choose_every_team<S: Stores>(state: &AppState<S>) -> Vec<(TeamId, Result<Vec<Activity>, String>)> {
    let edges = match state.servers.edges().await {
        Ok(edges) => edges,
        Err(error) => return vec![(TeamId::first(), Err(error.to_string()))],
    };
    let mut done = Vec::with_capacity(edges.len());
    for edge in edges {
        let told = state.edge(&edge.team).choose_servers().await.map_err(|e| e.to_string());
        if told.as_ref().is_ok_and(|told| !told.is_empty()) {
            state.changes.announce(Some(&edge.team)).await;
        }
        done.push((edge.team, told));
    }
    done
}

/// The most teams of one cloud whose addresses are seen to at once: each holds one of the connections kept for locks
/// until its provider answers, and those are few (`weft_adapter_postgres`'s `locks.rs`).
const TOGETHER: usize = 3;

/// What a team has in one cloud for a look to see to: its edge's address, and the addresses asked for that no edge holds.
#[derive(Default)]
struct ToSee {
    edge: bool,
    asked: Vec<EdgeAsked>,
}

/// What each team has in `cloud`.
async fn to_see<S: Stores>(state: &AppState<S>, cloud: CloudKind) -> Result<BTreeMap<TeamId, ToSee>, String> {
    let mut teams: BTreeMap<TeamId, ToSee> = BTreeMap::new();
    let edges = state.servers.edges().await.map_err(|e| e.to_string())?;
    for edge in edges.into_iter().filter(|edge| edge.cloud == cloud) {
        teams.entry(edge.team).or_default().edge = true;
    }
    let asked = state.servers.addresses_asked().await.map_err(|e| e.to_string())?;
    for asked in asked.into_iter().filter(|asked| asked.cloud == cloud) {
        teams.entry(asked.team.clone()).or_default().asked.push(asked);
    }
    Ok(teams)
}

/// The other half, for the teams with an address in `cloud`: the provider brought to each record, and every address asked
/// of it that no edge holds looked for (`Edge::settle`). What each team's log was told of it, and why any could not be:
/// one that failed keeps none of the team's others from its look. `TOGETHER` teams at once, so one whose account is slow
/// to answer for keeps the others from no look.
async fn bring_every_team_in<S: Stores>(
    state: &AppState<S>,
    cloud: CloudKind,
) -> Vec<(TeamId, Result<Activity, String>)> {
    let mut teams = match to_see(state, cloud).await {
        Ok(teams) => teams,
        Err(error) => return vec![(TeamId::first(), Err(error))],
    };
    let every = teams.keys().cloned().collect();
    let brought = teams_together(TOGETHER, every, |team| {
        let (state, to_see) = (state.clone(), teams.remove(&team).unwrap_or_default());
        async move {
            let provider = state
                .provider(cloud)
                .ok_or_else(|| format!("this control plane reaches no {} account", cloud.as_str()))?;
            let edge = state.edge(&team);
            let mut said = Vec::new();
            if to_see.edge {
                said.push(edge.bring_provider(provider).await);
            }
            for asked in &to_see.asked {
                said.push(edge.settle(provider, asked).await);
            }
            let said = said.into_iter().filter_map(Result::transpose);
            Ok(said.map(|said| said.map_err(|e| e.to_string())).collect::<Vec<_>>())
        }
    });
    let told = |(team, brought): (TeamId, Result<Vec<_>, String>)| {
        let brought = brought.unwrap_or_else(|error| vec![Err(error)]);
        brought.into_iter().map(move |said| (team.clone(), said))
    };
    brought.await.into_iter().flat_map(told).collect()
}

/// One look at every team's edge, both halves of it and one cloud after another, for whoever takes the loop's turn
/// itself: what each team wrote in its activity log, and why any could not look.
pub async fn edge_every_team<S: Stores>(state: &AppState<S>) -> Vec<(TeamId, Result<Vec<Activity>, String>)> {
    let mut done = choose_every_team(state).await;
    for cloud in CloudKind::ALL {
        let brought = bring_every_team_in(state, cloud).await.into_iter();
        done.extend(brought.map(|(team, told)| (team, told.map(|entry| vec![entry]))));
    }
    done
}

/// Looks at every team's edge every `EVERY` until the process stops, saying in its log what changed. Each cloud's
/// provider is asked in a loop of its own, which takes its turn once the servers are chosen: a provider that hangs keeps
/// the addresses it holds where they are, and no other cloud's, and no team's servers from being chosen and announced.
pub async fn run<S: Stores>(state: AppState<S>) {
    run_every(EVERY, state).await;
}

/// `run`, a look every `pause`.
pub(crate) async fn run_every<S: Stores>(pause: Duration, state: AppState<S>) {
    let (chosen, turns) = watch::channel(());
    let [first, second, third] = CloudKind::ALL.map(|cloud| bring(&state, cloud, turns.clone()));
    tokio::join!(choose(&state, pause, &chosen), first, second, third);
}

async fn choose<S: Stores>(state: &AppState<S>, pause: Duration, chosen: &watch::Sender<()>) {
    loop {
        tokio::time::sleep(pause).await;
        for (team, outcome) in choose_every_team(state).await {
            match outcome {
                Ok(told) => {
                    for entry in told {
                        eprintln!("edge: {team}: {}: {}", entry.what, entry.why);
                    }
                }
                Err(error) => eprintln!("edge: {team}: {error}"),
            }
        }
        chosen.send_replace(());
    }
}

async fn bring<S: Stores>(state: &AppState<S>, cloud: CloudKind, mut chosen: watch::Receiver<()>) {
    while chosen.changed().await.is_ok() {
        for (team, outcome) in bring_every_team_in(state, cloud).await {
            match outcome {
                Ok(entry) => eprintln!("edge: {team}: {}: {}", entry.what, entry.why),
                Err(error) => eprintln!("edge: {team}: {error}"),
            }
        }
    }
}
