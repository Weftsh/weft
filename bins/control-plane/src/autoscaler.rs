//! The autoscaler's loop (decision 0025): a look at each team's pool every half minute, on every control
//! plane that runs. Each team's look weighs, makes and removes only that team's servers, in that team's cloud
//! accounts (decision 0041, `specs/tla/ServerLifecycle.tla`). Two control planes ticking at once never pass an
//! account's limit: a server is made only after a reservation under it, a compare-and-set in the store
//! (`specs/tla/Autoscaler.tla`). A team with no cloud account is looked at too where it may spread a production
//! across its own servers (decision 0178), which is all it gets: nothing adds, moves or removes its servers.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use weft_application::{LookedAfter, Release};
use weft_domain::{ServerRecord, Spread, Standing, TeamId, Timestamp};
use weft_ports::{CloudStore, ServerStore, SpreadStore};

use crate::side_by_side::each_team;
use crate::state::{AppState, Stores};

/// How often the pool is looked at. Not a setting: the PRD keeps one, the limit on servers.
pub const EVERY: Duration = Duration::from_secs(30);

/// One look at `team`'s pool: the activity-log entries it wrote, and what it could not do. A server it makes calls home
/// with its own key, which names the team. Only a team with a `cloud` account has its plan read: no other adds a server.
pub async fn autoscale_once<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    cloud: bool,
) -> Result<LookedAfter, String> {
    let release = Release {
        control_plane: &state.public_url,
        keys: state.server_keys.as_ref(),
        team,
        releases: &state.releases_url,
        version: &state.release_version,
        release_key: crate::release_key::release_key(),
        stamp: crate::install_stamp::install_stamp(state.clock.now()),
    };
    // The apps the last failover pass left on failed servers wait for a server, as builds placed nowhere do.
    let stranded = state.stranded.of(team);
    let mut scaling = state.autoscaling(team);
    scaling.stranded = &stranded;
    // One that cannot be read is not "none": it is said, and no app that hangs on it is moved in this look.
    let bucket = if cloud { state.storage(team).connection().await.map(Some) } else { Ok(None) };
    scaling.bucket = bucket.as_ref().ok().and_then(|read| read.as_ref().map(Option::is_some));
    // A third server needs the plan (decision 0087): what it would add waits, said once in the team's log.
    scaling.plan = match if cloud { state.may_add_server(team).await } else { Ok(None) } {
        Ok(cap) => Ok(cap),
        Err(weft_application::PlanError::NeedsPlan(why)) => Err(why),
        Err(other) => return Err(other.to_string()),
    };
    let mut looked = scaling.tick(|kind| state.provider(kind), &release).await.map_err(|e| e.to_string())?;
    looked.failed.extend(bucket.err().map(|error| error.to_string()));
    Ok(looked)
}

/// One look at the pool of every team with a cloud account, and of every team without one that may spread a
/// production (`teams_to_look_at`): what each wrote, or why it could not look. One team's failure never keeps the
/// others from their look, and neither does a cloud slow to answer for it: they are taken side by side. A look that
/// wrote something (a server drained or added, an app's move booked, a spread made) moves where apps go: the team's
/// held claims look again at once.
pub async fn autoscale_every_team<S: Stores>(
    state: &AppState<S>,
) -> Vec<(TeamId, Result<LookedAfter, String>)> {
    let teams = match teams_to_look_at(state).await {
        Ok(teams) => teams,
        Err(error) => return vec![(TeamId::first(), Err(error))],
    };
    let clouds: BTreeSet<TeamId> =
        teams.iter().filter(|(_, cloud)| *cloud).map(|(team, _)| team.clone()).collect();
    each_team(teams.into_iter().map(|(team, _)| team).collect(), |team| {
        let (state, cloud) = (state.clone(), clouds.contains(&team));
        async move {
            let looked = autoscale_once(&state, &team, cloud).await?;
            if !looked.wrote.is_empty() {
                state.changes.announce(Some(&team)).await;
            }
            Ok(looked)
        }
    })
    .await
}

/// The teams `looked_at` says, from the store.
async fn teams_to_look_at<S: Stores>(state: &AppState<S>) -> Result<Vec<(TeamId, bool)>, String> {
    let clouds = state.clouds.teams().await.map_err(|e| e.to_string())?;
    let fleet = state.servers.fleet(Timestamp::from_millis(0)).await.map_err(|e| e.to_string())?;
    let spreads = state.servers.spreads().await.map_err(|e| e.to_string())?;
    Ok(looked_at(clouds, &fleet, &spreads))
}

/// Each team with a cloud account, then each without one that has two or more servers, one of them taking spreads,
/// or a spread to end (decision 0178), with whether it has a cloud account.
fn looked_at(clouds: Vec<TeamId>, fleet: &[ServerRecord], spreads: &[Spread]) -> Vec<(TeamId, bool)> {
    let mut servers: BTreeMap<&TeamId, (usize, bool)> = BTreeMap::new();
    for record in fleet.iter().filter(|r| r.standing != Standing::Retired) {
        let (count, taking) = servers.entry(&record.team).or_default();
        *count += 1;
        *taking |= record.takes_spreads;
    }
    let mut own: BTreeSet<&TeamId> = servers
        .into_iter()
        .filter(|(_, (count, taking))| *count >= 2 && *taking)
        .map(|(team, _)| team)
        .collect();
    own.extend(spreads.iter().map(|s| &s.team));
    let without: Vec<TeamId> = own.into_iter().filter(|team| !clouds.contains(team)).cloned().collect();
    clouds.into_iter().map(|team| (team, true)).chain(without.into_iter().map(|team| (team, false))).collect()
}

/// Looks at every team's pool every `EVERY` until the process stops, saying in its log what it did.
pub async fn run<S: Stores>(state: AppState<S>) {
    loop {
        tokio::time::sleep(EVERY).await;
        for (team, outcome) in autoscale_every_team(&state).await {
            let LookedAfter { wrote, failed } =
                outcome.unwrap_or_else(|error| LookedAfter { wrote: Vec::new(), failed: vec![error] });
            for entry in wrote {
                eprintln!("autoscaler: {team}: {}: {}", entry.what, entry.why);
            }
            for error in failed {
                eprintln!("autoscaler: {team}: {error}");
            }
        }
    }
}

#[cfg(test)]
#[path = "autoscaler_tests.rs"]
mod tests;
