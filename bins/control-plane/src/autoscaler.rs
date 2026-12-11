//! The autoscaler's loop (decision 0025): a look at each team's pool every half minute, on every control
//! plane that runs. Each team's look weighs, makes and removes only that team's servers, in that team's cloud
//! accounts (decision 0041, `specs/tla/ServerLifecycle.tla`). Two control planes ticking at once never pass an
//! account's limit: a server is made only after a reservation under it, a compare-and-set in the store
//! (`specs/tla/Autoscaler.tla`).

use std::time::Duration;

use weft_application::Release;
use weft_domain::{Activity, TeamId};
use weft_ports::CloudStore;

use crate::state::{AppState, Stores};

/// How often the pool is looked at. Not a setting: the PRD keeps one, the limit on servers.
pub const EVERY: Duration = Duration::from_secs(30);

/// One look at `team`'s pool: the activity-log entry it wrote, if any. A server it makes calls home with its
/// own key, which names the team.
pub async fn autoscale_once<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
) -> Result<Option<Activity>, String> {
    let release = Release {
        control_plane: &state.public_url,
        keys: state.server_keys.as_ref(),
        team,
        releases: &state.releases_url,
        version: &state.release_version,
    };
    // The apps the last failover pass left on failed servers wait for a server, as builds placed nowhere do.
    let stranded = state.stranded.of(team);
    let mut scaling = state.autoscaling(team);
    scaling.stranded = &stranded;
    // A third server needs the plan (decision 0087): what it would add waits, said once in the team's log.
    scaling.plan = match state.may_add_server(team).await {
        Ok(()) => Ok(()),
        Err(weft_application::PlanError::NeedsPlan(why)) => Err(why),
        Err(other) => return Err(other.to_string()),
    };
    scaling.tick(|kind| state.provider(kind), &release).await.map_err(|e| e.to_string())
}

/// One look at the pool of every team with a cloud account: what each wrote, or why it could not look. One
/// team's failure never keeps the others from their look. A look that wrote something (a server drained or added,
/// an app's move booked) moves where apps go: the team's held claims look again at once.
pub async fn autoscale_every_team<S: Stores>(
    state: &AppState<S>,
) -> Vec<(TeamId, Result<Option<Activity>, String>)> {
    let teams = match state.clouds.teams().await {
        Ok(teams) => teams,
        Err(error) => return vec![(TeamId::first(), Err(error.to_string()))],
    };
    let mut done = Vec::with_capacity(teams.len());
    for team in teams {
        let outcome = autoscale_once(state, &team).await;
        if matches!(outcome, Ok(Some(_))) {
            state.changes.announce(Some(&team)).await;
        }
        done.push((team, outcome));
    }
    done
}

/// Looks at every team's pool every `EVERY` until the process stops, saying in its log what it did.
pub async fn run<S: Stores>(state: AppState<S>) {
    loop {
        tokio::time::sleep(EVERY).await;
        for (team, outcome) in autoscale_every_team(&state).await {
            match outcome {
                Ok(Some(entry)) => eprintln!("autoscaler: {team}: {}: {}", entry.what, entry.why),
                Ok(None) => {}
                Err(error) => eprintln!("autoscaler: {team}: {error}"),
            }
        }
    }
}
