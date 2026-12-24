//! What each server's apps did lately, for the autoscaler (decision 0093), from the minutes agents send (decision
//! 0054): each server's CPU, as a share of the processors its agent said, and each app's requests and how long its
//! answers took, wherever it ran. An app is a project's production or its previews: a revision's minutes are its
//! app's, so an app that moved, or was deployed again, reads as one line.

use std::collections::{BTreeMap, BTreeSet};

use weft_domain::autoscale_load::PassedOver;
use weft_domain::{
    AppLoad, EnvTarget, Placement, Pool, PoolState, Project, ProjectId, ScalingPolicy, ServerId, ServerLoad,
    ServerRecord, Timestamp,
};
use weft_ports::{DeploymentStore, MINUTE_MS, MetricRow, MetricStore};

use crate::autoscaling::AutoscaleError;
use crate::whereabouts::Whereabouts;

/// How long after a minute ends it is read as whole: an agent sends a minute again as it grows, on each of its
/// turns, which a held claim keeps at most 20 s apart (decision 0043).
const SETTLE_MS: u64 = 30_000;

/// The team's minutes, as the autoscaler reads them.
#[derive(Debug, Clone, Default)]
pub struct Minutes {
    /// Each row of the window, with its project.
    pub rows: Vec<(ProjectId, MetricRow)>,
    /// The apps each revision runs as, whose project has both its production and its previews placed: a project with
    /// one of them placed has only its minutes.
    pub apps: BTreeMap<String, Vec<EnvTarget>>,
    /// Each project's name, for the activity log.
    pub names: BTreeMap<ProjectId, String>,
    /// The projects only their networks reach (decision 0167), whose production never spreads (decision 0178).
    pub private: BTreeSet<ProjectId>,
}

impl Minutes {
    /// The team's minutes the autoscaler weighs (decision 0093): those of its apps placed on servers, over the window
    /// it reads, with what each revision runs as of a project whose production and previews are both placed.
    pub(crate) async fn read<Me: MetricStore, Dp: DeploymentStore>(
        (metrics, deployments): (&Me, &Dp),
        policy: &ScalingPolicy,
        projects: &[Project],
        whereabouts: &Whereabouts,
        now: Timestamp,
    ) -> Result<Self, AutoscaleError> {
        let placed = |id: &ProjectId| whereabouts.placements.iter().any(|p| &p.project == id);
        let ours: Vec<ProjectId> = projects.iter().map(|p| p.id.clone()).filter(|id| placed(id)).collect();
        if ours.is_empty() {
            return Ok(Self::default());
        }
        let rows = metrics.read_projects(&ours, window_start(policy, now)).await?;
        let mut apps = BTreeMap::new();
        for project in both_placed(&whereabouts.placements).iter().filter(|p| ours.contains(p)) {
            let alias = deployments.alias(project).await?;
            let revisions = deployments.revisions(project).await?;
            apps.extend(revisions.iter().map(|r| (r.id.to_string(), r.runs_as(alias.current()).collect())));
        }
        let names = projects.iter().map(|p| (p.id.clone(), p.name.to_string())).collect();
        let private = projects.iter().filter(|p| p.access.private).map(|p| p.id.clone()).collect();
        Ok(Self { rows, apps, names, private })
    }
}

/// When the first of the `trend_minutes` whole minutes the autoscaler reads at `now` began, in milliseconds since
/// the Unix epoch.
pub fn window_start(policy: &ScalingPolicy, now: Timestamp) -> u64 {
    let settled = now.as_millis().saturating_sub(SETTLE_MS);
    let end = settled - settled % MINUTE_MS;
    end.saturating_sub(u64::from(policy.trend_minutes).saturating_mul(MINUTE_MS))
}

/// The projects whose production and previews are both placed: only their revisions' environments need reading.
pub fn both_placed(placements: &[Placement]) -> Vec<ProjectId> {
    let mut seen: BTreeMap<&ProjectId, (bool, bool)> = BTreeMap::new();
    for p in placements {
        let both = seen.entry(&p.project).or_default();
        match p.environment {
            EnvTarget::Production => both.0 = true,
            EnvTarget::Preview => both.1 = true,
        }
    }
    seen.into_iter()
        .filter(|(_, (production, previews))| *production && *previews)
        .map(|(p, _)| p.clone())
        .collect()
}

/// One server's minute: the CPU its apps were said to use, whether any of them said, and whether any app's minute
/// came from it at all.
#[derive(Debug, Clone, Copy, Default)]
struct ServerMinute {
    cpu_ms: u64,
    told: bool,
    sent: bool,
}

/// Each app's requests and slowest p95 each minute, wherever it ran.
type Asked = (Vec<u64>, Vec<u64>);

/// Gives each server of `pool` that is not booting the load its apps put on it over the window that ends before
/// `now`. A server that sent no minute was idle, unless its router is down, when what its apps did is not known.
pub fn add_loads(
    pool: &mut Pool,
    records: &[ServerRecord],
    whereabouts: &Whereabouts,
    minutes: &Minutes,
    policy: &ScalingPolicy,
    now: Timestamp,
) {
    let trend = usize::from(policy.trend_minutes.max(1));
    let sustained = usize::from(policy.sustained_minutes.max(1)).min(trend);
    let first = window_start(policy, now);
    let placed_alone = placed_alone(&whereabouts.placements);
    let mut asked: BTreeMap<(ProjectId, EnvTarget), Asked> = BTreeMap::new();
    let mut servers: BTreeMap<&str, Vec<ServerMinute>> = BTreeMap::new();
    let mut used: BTreeMap<(&str, ProjectId, EnvTarget), u64> = BTreeMap::new();
    for (project, row) in &minutes.rows {
        let Some(i) =
            row.minute.checked_sub(first).map(|ms| ms / MINUTE_MS).and_then(|i| usize::try_from(i).ok())
        else {
            continue;
        };
        if i >= trend {
            continue;
        }
        let alone = || placed_alone.get(project).copied();
        let ran_as = minutes.apps.get(&row.revision).and_then(|apps| ran_as(apps, project, row, whereabouts));
        let Some(environment) = ran_as.or_else(alone) else { continue };
        let app =
            asked.entry((project.clone(), environment)).or_insert_with(|| (vec![0; trend], vec![0; trend]));
        if let (Some(requests), Some(p95)) = (app.0.get_mut(i), app.1.get_mut(i)) {
            *requests = requests.saturating_add(row.totals.requests);
            *p95 = (*p95).max(row.totals.p95_us);
        }
        let server =
            servers.entry(row.server.as_str()).or_insert_with(|| vec![ServerMinute::default(); trend]);
        if let Some(minute) = server.get_mut(i) {
            minute.sent = true;
            if let Some(cpu_ms) = row.totals.cpu_ms {
                minute.told = true;
                minute.cpu_ms = minute.cpu_ms.saturating_add(cpu_ms);
                if i >= trend - sustained {
                    let app_used =
                        used.entry((row.server.as_str(), project.clone(), environment)).or_default();
                    *app_used = app_used.saturating_add(cpu_ms);
                }
            }
        }
    }
    for server in pool.servers.iter_mut().filter(|s| s.state != PoolState::Provisioning) {
        let record = records.iter().find(|r| r.id == server.id);
        let router_down = record.is_some_and(|r| r.router_down);
        let told = servers.get(server.id.as_str());
        let cpu_ms = (0..trend)
            .map(|i| match told.and_then(|minutes| minutes.get(i)) {
                Some(minute) if minute.told => Some(minute.cpu_ms),
                Some(minute) if minute.sent => None,
                _ if router_down => None,
                _ => Some(0),
            })
            .collect();
        let seen = Seen { asked: &asked, used: &used, trend };
        let apps = apps_on(&server.id, whereabouts, minutes, &seen);
        server.load = ServerLoad { cpus: record.and_then(|r| r.cpus), cpu_ms, apps };
    }
}

/// Which of `apps`, those `row`'s revision runs as, its minute is: a promoted preview is production's app wherever it
/// ran, but for the server that has the project's previews and not its production, where it runs as the preview it was
/// made as.
fn ran_as(
    apps: &[EnvTarget],
    project: &ProjectId,
    row: &MetricRow,
    whereabouts: &Whereabouts,
) -> Option<EnvTarget> {
    let [made_as, promoted @ ..] = apps else { return None };
    let placed_there = |environment| {
        let mut placements = whereabouts.placements.iter();
        placements
            .any(|p| &p.project == project && p.environment == environment && p.server.as_str() == row.server)
    };
    let spread_there =
        whereabouts.spreads.iter().any(|s| &s.project == project && s.server.as_str() == row.server);
    let only_previews = placed_there(*made_as) && !placed_there(EnvTarget::Production) && !spread_there;
    if only_previews { Some(*made_as) } else { promoted.first().or(Some(made_as)).copied() }
}

/// What the window's minutes say of each app: its requests and slowest p95 each minute wherever it ran, and the CPU
/// it used on each server over the sustained minutes.
struct Seen<'a, 'r> {
    asked: &'a BTreeMap<(ProjectId, EnvTarget), Asked>,
    used: &'a BTreeMap<(&'r str, ProjectId, EnvTarget), u64>,
    trend: usize,
}

/// What `server` runs: each app placed on it, and each production's spread on it that still runs (decision 0178),
/// which never moves and counts as one of its apps.
fn apps_on(
    server: &ServerId,
    whereabouts: &Whereabouts,
    minutes: &Minutes,
    seen: &Seen<'_, '_>,
) -> Vec<AppLoad> {
    let line = |project: &ProjectId, environment: EnvTarget, memory_mb: u64| {
        let (requests, p95_us) = seen
            .asked
            .get(&(project.clone(), environment))
            .cloned()
            .unwrap_or_else(|| (vec![0; seen.trend], vec![0; seen.trend]));
        let cpu_ms = seen.used.get(&(server.as_str(), project.clone(), environment)).copied().unwrap_or(0);
        AppLoad {
            project: project.clone(),
            environment,
            name: name(minutes, project, environment),
            memory_mb,
            movable: false,
            pinned_by: None,
            passed_over: whereabouts.only_here(project, environment).then_some(PassedOver::Folder),
            may_spread: may_spread(project, environment, minutes, whereabouts),
            spread: false,
            requests,
            p95_us,
            cpu_ms,
        }
    };
    let placed = whereabouts.placements.iter().filter(|p| &p.server == server).map(|placement| AppLoad {
        movable: movable(placement, whereabouts),
        pinned_by: pinned_by(placement, whereabouts),
        ..line(&placement.project, placement.environment, placement.memory_mb)
    });
    let spreads = whereabouts.spreads.iter().filter(|s| &s.server == server && s.phase.runs());
    let spread =
        spreads.map(|s| AppLoad { spread: true, ..line(&s.project, EnvTarget::Production, s.memory_mb) });
    placed.chain(spread).collect()
}

/// Whether `project`'s `environment` may spread (decision 0178): only a production anyone may reach, whose build another
/// server can get, not moving now.
fn may_spread(
    project: &ProjectId,
    environment: EnvTarget,
    minutes: &Minutes,
    whereabouts: &Whereabouts,
) -> bool {
    let moving = whereabouts
        .moving
        .iter()
        .any(|m| m.phase.in_flight() && &m.project == project && m.environment == environment);
    let kept = minutes.private.contains(project) || whereabouts.only_here(project, environment);
    environment == EnvTarget::Production && !kept && !moving
}

/// Each project with only one of its production and its previews placed, and which.
fn placed_alone(placements: &[Placement]) -> BTreeMap<ProjectId, EnvTarget> {
    let both = both_placed(placements);
    placements
        .iter()
        .filter(|p| !both.contains(&p.project))
        .map(|p| (p.project.clone(), p.environment))
        .collect()
}

/// `shop's production`, `shop's previews`.
fn name(minutes: &Minutes, project: &ProjectId, environment: EnvTarget) -> String {
    let project = minutes.names.get(project).cloned().unwrap_or_else(|| project.to_string());
    match environment {
        EnvTarget::Production => format!("{project}'s production"),
        EnvTarget::Preview => format!("{project}'s previews"),
    }
}

/// Whether the autoscaler may move it: not a production a custom domain pins nor an app with its only build there (decision
/// 0071), and not moving now.
fn movable(placement: &Placement, whereabouts: &Whereabouts) -> bool {
    let moving = whereabouts.moving.iter().any(|m| m.phase.in_flight() && m.of(placement));
    let only_here = whereabouts.only_here(&placement.project, placement.environment);
    pinned_by(placement, whereabouts).is_none() && !only_here && !moving
}

/// The first by name of the custom domains that pin it to its server (decision 0071).
fn pinned_by(placement: &Placement, whereabouts: &Whereabouts) -> Option<String> {
    let domains = whereabouts.pinned.get(&placement.project);
    let pinning = domains.filter(|_| placement.environment == EnvTarget::Production)?;
    pinning.iter().map(|domain| domain.as_str()).min().map(str::to_owned)
}

#[cfg(test)]
#[path = "pool_load_tests.rs"]
mod tests;
