//! Edge mode's loop (decision 0086): each team's edge looked at every half minute, on every control plane that runs.
//! A holder or standby that can no longer hold the address is replaced by compare-and-set, and the provider is
//! brought to the record under the team's edge lock, so two control planes looking at once agree
//! (`specs/tla/EdgeAddress.tla`).

use std::collections::BTreeMap;

use weft_application::Edge;
use weft_domain::{Activity, CloudKind, TeamId};
use weft_ports::{Clock, EdgeStore, Ids, Sealer};

use crate::autoscaler::EVERY;
use crate::side_by_side::each_team;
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
        }
    }
}

/// One look at every team's edge: what each wrote in its activity log, or why it could not look. One team's failure
/// never keeps the others from their look, and neither does a cloud slow to answer for it: they are taken side by
/// side. A team whose holder or standby changed is announced: its servers' routing tables say who passes its
/// requests, and its names point back at its servers while no server holds the address.
pub async fn edge_every_team<S: Stores>(state: &AppState<S>) -> Vec<(TeamId, Result<Vec<Activity>, String>)> {
    let edges = match state.servers.edges().await {
        Ok(edges) => edges,
        Err(error) => return vec![(TeamId::first(), Err(error.to_string()))],
    };
    let clouds: BTreeMap<TeamId, CloudKind> = edges.into_iter().map(|edge| (edge.team, edge.cloud)).collect();
    each_team(clouds.keys().cloned().collect(), |team| {
        let (state, cloud) = (state.clone(), clouds.get(&team).copied());
        async move {
            let cloud = cloud.ok_or("it has no edge")?;
            let told = match state.provider(cloud) {
                Some(provider) => state.edge(&team).pass(provider).await.map_err(|e| e.to_string())?,
                None => return Err(format!("this control plane reaches no {} account", cloud.as_str())),
            };
            if !told.is_empty() {
                state.changes.announce(Some(&team)).await;
            }
            Ok(told)
        }
    })
    .await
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
