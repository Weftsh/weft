//! Edge mode's loop (decision 0086): each team's edge looked at every half minute, on every control plane that runs.
//! A holder or standby that can no longer hold the address is replaced by compare-and-set, and the provider is
//! brought to the record under the team's edge lock, so two control planes looking at once agree
//! (`specs/tla/EdgeAddress.tla`).

use weft_application::Edge;
use weft_domain::{Activity, TeamId};
use weft_ports::{Clock, EdgeStore, Ids, Sealer};

use crate::autoscaler::EVERY;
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

/// One look at every team's edge, and at every address asked of a provider that no edge holds (`Edge::settle`): what each
/// wrote in its team's activity log, or why it could not look. One failure never keeps the others from their look. A team whose holder or standby changed is announced: its servers' routing
/// tables say who passes its requests, and its names point back at its servers while no server holds the address.
pub async fn edge_every_team<S: Stores>(state: &AppState<S>) -> Vec<(TeamId, Result<Vec<Activity>, String>)> {
    let edges = match state.servers.edges().await {
        Ok(edges) => edges,
        Err(error) => return vec![(TeamId::first(), Err(error.to_string()))],
    };
    let mut done = Vec::with_capacity(edges.len());
    for edge in edges {
        let outcome = match state.provider(edge.cloud) {
            Some(provider) => state.edge(&edge.team).pass(provider).await.map_err(|e| e.to_string()),
            None => Err(format!("this control plane reaches no {} account", edge.cloud.as_str())),
        };
        if outcome.as_ref().is_ok_and(|told| !told.is_empty()) {
            state.changes.announce(Some(&edge.team)).await;
        }
        done.push((edge.team, outcome));
    }
    match state.servers.addresses_asked().await {
        Ok(asked) => {
            for asked in asked {
                let outcome = match state.provider(asked.cloud) {
                    Some(provider) => state.edge(&asked.team).settle(provider, &asked).await,
                    None => Ok(None),
                };
                let outcome = outcome.map(|told| told.into_iter().collect()).map_err(|e| e.to_string());
                done.push((asked.team, outcome));
            }
        }
        Err(error) => done.push((TeamId::first(), Err(error.to_string()))),
    }
    done
}

/// Looks at every team's edge every `EVERY` until the process stops, saying in its log what changed.
pub async fn run<S: Stores>(state: AppState<S>) {
    loop {
        tokio::time::sleep(EVERY).await;
        for (team, outcome) in edge_every_team(&state).await {
            match outcome {
                Ok(told) if told.is_empty() => {}
                Ok(told) => {
                    for entry in told {
                        eprintln!("edge: {team}: {}: {}", entry.what, entry.why);
                    }
                }
                Err(error) => eprintln!("edge: {team}: {error}"),
            }
        }
    }
}
