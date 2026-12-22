//! Edge mode's loop (decision 0086): each team's edge looked at every half minute, on every control plane that runs.
//! A holder or standby that can no longer hold the address is replaced by compare-and-set, for every team, before any
//! provider is asked; and each provider is brought to the record under the team's edge lock, so two control planes
//! looking at once agree (`specs/tla/EdgeAddress.tla`).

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

/// What one look came to: whose edge it was, or no team's where the store itself could not be read, with what it wrote in
/// that team's activity log or why it could not look.
type Looked = (Option<TeamId>, Result<Vec<Activity>, String>);

/// The first half of a look at every team's edge: what each wrote in its activity log, or why it could not look. It
/// asks no provider, so none can keep a team waiting, and one team's failure never keeps the others from their look. A
/// team whose holder or standby changed is announced: its servers' routing tables say who passes its requests, and its
/// names point back at its servers while no server holds the address.
async fn choose_every_team<S: Stores>(state: &AppState<S>) -> Vec<Looked> {
    let edges = match state.servers.edges().await {
        Ok(edges) => edges,
        Err(error) => return vec![(None, Err(error.to_string()))],
    };
    let mut done = Vec::with_capacity(edges.len());
    for edge in edges {
        let told = state.edge(&edge.team).choose_servers().await.map_err(|e| e.to_string());
        if told.as_ref().is_ok_and(|told| !told.is_empty()) {
            state.changes.announce(Some(&edge.team)).await;
        }
        done.push((Some(edge.team), told));
    }
    done
}

/// The most teams of one cloud whose addresses are seen to at once: each holds one of the connections kept for locks
/// until its provider answers, and those are few (`weft_adapter_postgres`'s `locks.rs`).
const TOGETHER: usize = 3;
// Every cloud is looked at beside the others. However slow all of them are, six locks are left for what people ask.
const _: () = assert!(TOGETHER * CloudKind::ALL.len() + 6 <= weft_adapter_postgres::MOST_LOCKS as usize);

/// The other half, for the teams whose address is in `cloud`: the provider brought to each record, then asked of every
/// address that was asked of it and that no edge holds (`Edge::settle`). What each wrote in its team's activity log, or
/// why it could not. `TOGETHER` teams at once, so one whose account is slow to answer for keeps the others from no look.
async fn bring_every_team_in<S: Stores>(state: &AppState<S>, cloud: CloudKind) -> Vec<Looked> {
    let edges = match state.servers.edges().await {
        Ok(edges) => edges,
        Err(error) => return vec![(None, Err(error.to_string()))],
    };
    let teams = edges.into_iter().filter(|edge| edge.cloud == cloud).map(|edge| edge.team).collect();
    let brought = teams_together(TOGETHER, teams, |team| {
        let state = state.clone();
        async move {
            let provider = state
                .provider(cloud)
                .ok_or_else(|| format!("this control plane reaches no {} account", cloud.as_str()))?;
            let brought = state.edge(&team).bring_provider(provider).await;
            brought.map(|told| told.into_iter().collect()).map_err(|e| e.to_string())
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
    let settled = teams_together(TOGETHER, teams, |team| {
        let (state, asked) = (state.clone(), asked.next());
        async move {
            let provider = asked.as_ref().and_then(|asked| state.provider(asked.cloud));
            let (Some(asked), Some(provider)) = (&asked, provider) else { return Ok(Vec::new()) };
            let settled = state.edge(&team).settle(provider, asked).await;
            settled.map(|told| told.into_iter().collect()).map_err(|e| e.to_string())
        }
    });
    settled.await.into_iter().map(|(team, told)| (Some(team), told)).collect()
}

/// One look at every team's edge, both halves of it and one cloud after another, for whoever takes the loop's turn
/// itself: what each team wrote in its activity log, and why any could not look.
pub async fn edge_every_team<S: Stores>(state: &AppState<S>) -> Vec<Looked> {
    let mut done = choose_every_team(state).await;
    for cloud in CloudKind::ALL {
        done.extend(bring_every_team_in(state, cloud).await);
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

/// The lines the control plane's log keeps of one look, the team named where it was one's.
fn said(whose: Option<&TeamId>, outcome: &Result<Vec<Activity>, String>) -> Vec<String> {
    let edge = whose.map_or_else(|| "edge".to_owned(), |team| format!("edge: {team}"));
    match outcome {
        Ok(told) => told.iter().map(|entry| format!("{edge}: {}: {}", entry.what, entry.why)).collect(),
        Err(error) => vec![format!("{edge}: {error}")],
    }
}

fn say(looked: Vec<Looked>) {
    for (whose, outcome) in looked {
        for line in said(whose.as_ref(), &outcome) {
            eprintln!("{line}");
        }
    }
}

async fn choose<S: Stores>(state: &AppState<S>, pause: Duration, chosen: &watch::Sender<()>) {
    loop {
        tokio::time::sleep(pause).await;
        say(choose_every_team(state).await);
        chosen.send_replace(());
    }
}

async fn bring<S: Stores>(state: &AppState<S>, cloud: CloudKind, mut chosen: watch::Receiver<()>) {
    while chosen.changed().await.is_ok() {
        say(bring_every_team_in(state, cloud).await);
    }
}

#[cfg(test)]
#[path = "edge_tests.rs"]
mod tests;
