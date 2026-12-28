//! The autoscaler's loop (decision 0025): a look at each team's pool every half minute, on every control
//! plane that runs. Each team's look weighs, makes and removes only that team's servers, in that team's cloud
//! accounts (decision 0041, `specs/tla/ServerLifecycle.tla`). Two control planes ticking at once never pass an
//! account's limit: a server is made only after a reservation under it, a compare-and-set in the store
//! (`specs/tla/Autoscaler.tla`). A team with no cloud account is looked at too where it may spread a production
//! across its own servers (decision 0178), which is all it gets: nothing adds, moves or removes its servers.

use std::collections::{BTreeMap, BTreeSet};
use std::slice::from_ref;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use weft_adapter_postgres::in_places;
use weft_application::{AppRows, AutoscaleError, LookedAfter, PoolRows, Release};
use weft_domain::{ScalingPolicy, ServerRecord, Spread, Standing, TeamId, Timestamp};
use weft_ports::{CloudStore, ServerStore, ServerStoreError, SpreadStore};

use crate::side_by_side::each_team;
use crate::state::{AppState, Stores};

/// How often the pool is looked at. Not a setting: the PRD keeps one, the limit on servers.
pub const EVERY: Duration = Duration::from_secs(30);

/// One look at `team`'s pool, for which it reads that team's rows alone, for a caller with no place of the loops'.
pub async fn autoscale_once<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    cloud: bool,
) -> Result<LookedAfter, String> {
    let rows = team_rows(state, team, cloud).await.map_err(|e| e.to_string())?;
    look(state, team, cloud, &rows).await
}

/// Every team's spreads, and when their read began: the first of what a look goes by.
type Spreads = (Timestamp, Vec<Spread>);

async fn spreads<S: Stores>(state: &AppState<S>) -> Result<Spreads, ServerStoreError> {
    let since = state.clock.now();
    // ast-grep-ignore: every-teams-rows-for-one -- every team's look goes by them (decision 1240).
    Ok((since, state.servers.spreads().await?))
}

/// What a look at `team` goes by, read now; `cloud` says whether it has a cloud account.
async fn team_rows<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    cloud: bool,
) -> Result<PoolRows, AutoscaleError> {
    let team = from_ref(team);
    pool_rows(state, team, if cloud { team } else { &[] }, spreads(state).await?).await
}

/// What a look at each of `teams` goes by, each part of it in one read for all of them, after `spreads`. Only those
/// `with_cloud`, with a cloud account, have their plan read (decision 0087): no other adds a server.
async fn pool_rows<S: Stores>(
    state: &AppState<S>,
    teams: &[TeamId],
    with_cloud: &[TeamId],
    (since, spreads): Spreads,
) -> Result<PoolRows, AutoscaleError> {
    let (clouds, servers, activity) = (&*state.clouds, &*state.servers, &*state.activity);
    let rows = PoolRows::read(clouds, servers, activity, &*state.clock, teams).await?;
    let apps = AppRows::read(&*state.projects, servers, spreads, teams).await?;
    let (domains, jobs) = (&*state.custom_domains, &*state.jobs);
    let published = state.names_published.load(Ordering::Relaxed);
    let rows = rows.with_apps(apps, since);
    let rows = rows.with_pins_and_waiting(domains, servers, published, jobs, &*state.clock).await?;
    let rows = rows.with_edges(servers, teams).await?.with_buckets(&*state.storage, teams).await;
    let did = (&*state.metrics, &*state.deployments);
    let rows = rows.with_loads_and_only_builds(did, &ScalingPolicy::default(), &*state.clock, teams).await?;
    match state.plan() {
        Some(plan) => Ok(plan.with_plans(rows, with_cloud).await?),
        None => Ok(rows),
    }
}

/// What a server made for `team` installs, and calls home with.
fn release<'a, S: Stores>(state: &'a AppState<S>, team: &'a TeamId) -> Release<'a> {
    Release {
        control_plane: &state.public_url,
        keys: state.server_keys.as_ref(),
        team,
        releases: &state.releases_url,
        version: &state.release_version,
        release_key: crate::release_key::release_key(),
        stamp: crate::install_stamp::install_stamp(state.clock.now()),
    }
}

/// One look at `team`'s pool, going by its part of `rows`: the activity-log entries it wrote, and what it
/// could not do. A server it makes calls home with its own key, which names the team. A third needs the plan (decision
/// 0087): what it would add waits, said once in the team's log.
async fn look<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    cloud: bool,
    rows: &PoolRows,
) -> Result<LookedAfter, String> {
    let release = release(state, team);
    // The apps the last failover pass left on failed servers wait for a server, as builds placed nowhere do.
    let stranded = state.without_server.stranded.of(team);
    // So do those that the last pass of the moves loop found no server with enough memory for.
    let still_short = state.without_server.still_short.of(team);
    let kept = state.kept_builds(team);
    let mut scaling = state.autoscaling(team);
    scaling.stranded = &stranded;
    scaling.still_short = &still_short;
    scaling.kept = &kept;
    let again = || team_rows(state, team, cloud);
    let looked = scaling.tick_on(rows, again, |kind| state.provider(kind), &release).await;
    looked.map_err(|e| e.to_string())
}

/// One look at the pool of every team with a cloud account, and of every team without one that may spread a
/// production (`teams_to_look_at`): what each wrote, or why it could not look. What they go by is read once for all of
/// them, and each look goes by its own team's (decision 1240): where that read fails, no team is looked at, but for the
/// read of their buckets, whose failure comes last here, once, and which each look does without. After it,
/// one team's failure never keeps the others from their look, and neither does a cloud slow to answer for it: they are
/// taken side by side. A look that wrote something (a server drained or added, an app's move booked, a spread made)
/// moves where apps go: the team's held claims look again at once. All it asks the database it asks in the places the loops
/// share, and it holds none while a cloud is asked or a team's lock waited for (decision 1288).
pub async fn autoscale_every_team<S: Stores>(
    state: &AppState<S>,
) -> Vec<(TeamId, Result<LookedAfter, String>)> {
    let places = state.database.loop_places.in_a_row();
    let (teams, clouds, rows) = match in_places(&places, Box::pin(what_a_pass_reads(state))).await {
        Ok((teams, clouds, rows)) => (teams, clouds, Arc::new(rows)),
        Err(error) => return vec![(TeamId::first(), Err(error))],
    };
    let unread = rows.buckets_unread().map(|error| (TeamId::first(), Err(error.to_string())));
    let mut looks = each_team(teams, |team| {
        let (state, cloud, rows) = (state.clone(), clouds.contains(&team), Arc::clone(&rows));
        let places = places.clone();
        async move {
            let looks = async {
                let looked = look(&state, &team, cloud, &rows).await?;
                if !looked.wrote.is_empty() {
                    state.changes.announce(Some(&team)).await;
                }
                Ok(looked)
            };
            // Boxed: all that a look may do is too much for the stack of a thread to be handed on by value.
            in_places(&places, Box::pin(looks)).await
        }
    })
    .await;
    looks.extend(unread);
    looks
}

/// The teams a pass looks at, those of them with a cloud account, and what every look goes by.
async fn what_a_pass_reads<S: Stores>(
    state: &AppState<S>,
) -> Result<(Vec<TeamId>, Vec<TeamId>, PoolRows), String> {
    let (teams, spreads) = teams_to_look_at(state).await?;
    let clouds: Vec<TeamId> =
        teams.iter().filter(|(_, cloud)| *cloud).map(|(team, _)| team.clone()).collect();
    let teams: Vec<TeamId> = teams.into_iter().map(|(team, _)| team).collect();
    let rows = pool_rows(state, &teams, &clouds, spreads).await.map_err(|e| e.to_string())?;
    Ok((teams, clouds, rows))
}

/// The teams `looked_at` says, from the store, and the spreads it went by, which their looks go by as well.
async fn teams_to_look_at<S: Stores>(state: &AppState<S>) -> Result<(Vec<(TeamId, bool)>, Spreads), String> {
    let clouds = state.clouds.teams().await.map_err(|e| e.to_string())?;
    let fleet = state.servers.fleet(Timestamp::from_millis(0)).await.map_err(|e| e.to_string())?;
    let spreads = spreads(state).await.map_err(|e| e.to_string())?;
    Ok((looked_at(clouds, &fleet, &spreads.1), spreads))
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

/// Looks at every team's pool every `EVERY` until the process stops.
pub async fn run<S: Stores>(state: AppState<S>) {
    loop {
        tokio::time::sleep(EVERY).await;
        pass(&state).await;
    }
}

/// One look at every team's pool, saying in the process's log what it did.
async fn pass<S: Stores>(state: &AppState<S>) {
    for (team, outcome) in autoscale_every_team(state).await {
        let LookedAfter { wrote, failed, .. } =
            outcome.unwrap_or_else(|error| LookedAfter { failed: vec![error], ..LookedAfter::default() });
        for entry in wrote {
            tracing::info!(%team, what = entry.what, why = entry.why, "the autoscaler looked after a pool");
        }
        for error in failed {
            tracing::error!(%team, error, "the autoscaler could not look after a pool");
        }
    }
}

#[cfg(test)]
#[path = "autoscaler_reads_tests.rs"]
mod reads_tests;
#[cfg(test)]
#[path = "autoscaler_tests.rs"]
mod tests;
