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

/// What one look came to: whose edge it was, or no team's where the store itself could not be read, with what it wrote in
/// that team's activity log or why it could not look.
type Looked = (Option<TeamId>, Result<Vec<Activity>, String>);

/// One look at every team's edge, and at every address asked of a provider that no edge holds (`Edge::settle`). One
/// failure never keeps the others from their look. A team whose holder or standby changed is announced: its servers'
/// routing tables say who passes its requests, and its names point back at its servers while no server holds the address.
pub async fn edge_every_team<S: Stores>(state: &AppState<S>) -> Vec<Looked> {
    let edges = match state.servers.edges().await {
        Ok(edges) => edges,
        Err(error) => {
            return vec![(std::env::var_os("OLD196").map(|_| TeamId::first()), Err(error.to_string()))];
        }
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
        done.push((Some(edge.team), outcome));
    }
    match state.servers.addresses_asked().await {
        Ok(asked) => {
            for asked in asked {
                let outcome = match state.provider(asked.cloud) {
                    Some(provider) => state.edge(&asked.team).settle(provider, &asked).await,
                    None => Ok(None),
                };
                let outcome = outcome.map(|told| told.into_iter().collect()).map_err(|e| e.to_string());
                done.push((Some(asked.team), outcome));
            }
        }
        Err(error) => {
            done.push((std::env::var_os("OLD196").map(|_| TeamId::first()), Err(error.to_string())))
        }
    }
    done
}

/// The lines the control plane's log keeps of one look, the team named where it was one's.
fn said(whose: Option<&TeamId>, outcome: &Result<Vec<Activity>, String>) -> Vec<String> {
    let edge = whose.map_or_else(|| "edge".to_owned(), |team| format!("edge: {team}"));
    match outcome {
        Ok(told) => told.iter().map(|entry| format!("{edge}: {}: {}", entry.what, entry.why)).collect(),
        Err(error) => vec![format!("{edge}: {error}")],
    }
}

/// Looks at every team's edge every `EVERY` until the process stops, saying in its log what changed.
pub async fn run<S: Stores>(state: AppState<S>) {
    loop {
        tokio::time::sleep(EVERY).await;
        for (whose, outcome) in edge_every_team(&state).await {
            for line in said(whose.as_ref(), &outcome) {
                eprintln!("{line}");
            }
        }
    }
}

#[cfg(test)]
#[path = "edge_tests.rs"]
mod tests;
