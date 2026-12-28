//! What each server's apps did lately, for the autoscaler (decision 0093), from the minutes agents send (decision
//! 0054): each server's CPU, as a share of the processors its agent said, and each app's requests and how long its
//! answers took, wherever it ran. An app is a project's production or its previews: a revision's minutes are its
//! app's, so an app that moved, or was deployed again, reads as one line.

use std::collections::{BTreeMap, BTreeSet};

use weft_domain::autoscale_load::PassedOver;
use weft_domain::{
    AppLoad, EnvTarget, Placement, Pool, PoolState, Project, ProjectId, RevisionId, ScalingPolicy, ServerId,
    ServerLoad, ServerRecord, Timestamp,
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
    /// The projects whose production spreads to no server (decision 0178): those only their networks reach (decision 0167),
    /// and those their teams stopped, of which nothing runs.
    pub spread_nowhere: BTreeSet<ProjectId>,
}

/// What placed apps did, as read once for one team or for many (decision 1240).
#[derive(Debug, Clone)]
pub(crate) struct Did {
    /// When it was read. The window it is weighed over ends before this and not before the look: a minute that ended
    /// since was not asked for, and would read as one in which nothing ran.
    at: Timestamp,
    projects: BTreeMap<ProjectId, ProjectDid>,
}

#[derive(Debug, Clone, Default)]
struct ProjectDid {
    rows: Vec<MetricRow>,
    /// What each revision with a row runs as, where the project's production and previews are both placed.
    runs_as: BTreeMap<String, Vec<EnvTarget>>,
}

impl Did {
    /// What the autoscaler weighs (decision 0093) of those of `projects` that `placements` have on a server: their minutes
    /// over the window it reads, and what each revision with one runs as.
    pub(crate) async fn read<'p>(
        (metrics, deployments): (&impl MetricStore, &impl DeploymentStore),
        policy: &ScalingPolicy,
        projects: impl IntoIterator<Item = &'p Project>,
        placements: &[Placement],
        now: Timestamp,
    ) -> Result<Self, AutoscaleError> {
        let placed: BTreeSet<&ProjectId> = placements.iter().map(|p| &p.project).collect();
        let ours = projects.into_iter().map(|p| &p.id).filter(|id| placed.contains(id));
        let ours: Vec<ProjectId> = ours.cloned().collect();
        let mut did: BTreeMap<ProjectId, ProjectDid> = BTreeMap::new();
        if ours.is_empty() {
            return Ok(Self { at: now, projects: did });
        }
        for (project, row) in metrics.read_projects(&ours, window_start(policy, now)).await? {
            did.entry(project).or_default().rows.push(row);
        }
        let mut ran = BTreeSet::new();
        for project in both_placed(placements) {
            let rows = did.get(&project).into_iter().flat_map(|did| &did.rows);
            let ids = rows.filter_map(|row| RevisionId::parse(&row.revision).ok());
            ran.extend(ids.map(|id| (project.clone(), id)));
        }
        if !ran.is_empty() {
            for ((project, id), (revision, alias)) in deployments.named(&ran).await? {
                let runs_as = revision.runs_as(alias.current()).collect();
                did.entry(project).or_default().runs_as.insert(id.to_string(), runs_as);
            }
        }
        Ok(Self { at: now, projects: did })
    }

    /// That of the projects in `theirs`.
    pub(crate) fn of(&self, theirs: &BTreeSet<&ProjectId>) -> Self {
        let did = theirs.iter().filter_map(|id| Some(((*id).clone(), self.projects.get(id)?.clone())));
        Self { at: self.at, projects: did.collect() }
    }

    /// Gives each server of `pool`, that of the one team whose all `projects` are, the load its apps put on it (`add_loads`).
    pub(crate) fn weigh(
        self,
        pool: &mut Pool,
        records: &[ServerRecord],
        whereabouts: &Whereabouts,
        projects: &[Project],
        policy: &ScalingPolicy,
    ) {
        let spreads_nowhere = |p: &&Project| p.access.private || p.stopped.is_some();
        let mut minutes = Minutes {
            names: projects.iter().map(|p| (p.id.clone(), p.name.to_string())).collect(),
            spread_nowhere: projects.iter().filter(spreads_nowhere).map(|p| p.id.clone()).collect(),
            ..Minutes::default()
        };
        for (project, did) in self.projects {
            minutes.rows.extend(did.rows.into_iter().map(|row| (project.clone(), row)));
            minutes.apps.extend(did.runs_as);
        }
        add_loads(pool, records, whereabouts, &minutes, policy, self.at);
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

/// Which of the window's `trend` minutes, from `first` on, `row` is of, if any.
fn minute_of(row: &MetricRow, first: u64, trend: usize) -> Option<usize> {
    let i = usize::try_from(row.minute.checked_sub(first)? / MINUTE_MS).ok()?;
    (i < trend).then_some(i)
}

/// Each server's minutes. It is given nothing that says which app a row is, so a row that is no known app's still
/// counts for its server, which would look idle without it.
fn server_minutes(
    rows: &[(ProjectId, MetricRow)],
    first: u64,
    trend: usize,
) -> BTreeMap<&str, Vec<ServerMinute>> {
    let mut servers: BTreeMap<&str, Vec<ServerMinute>> = BTreeMap::new();
    for (_, row) in rows {
        let Some(i) = minute_of(row, first, trend) else { continue };
        let server =
            servers.entry(row.server.as_str()).or_insert_with(|| vec![ServerMinute::default(); trend]);
        if let Some(minute) = server.get_mut(i) {
            minute.sent = true;
            if let Some(cpu_ms) = row.totals.cpu_ms {
                minute.told = true;
                minute.cpu_ms = minute.cpu_ms.saturating_add(cpu_ms);
            }
        }
    }
    servers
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
    let servers = server_minutes(&minutes.rows, first, trend);
    let mut used: BTreeMap<(&str, ProjectId, EnvTarget), u64> = BTreeMap::new();
    for (project, row) in &minutes.rows {
        let Some(i) = minute_of(row, first, trend) else { continue };
        let alone = || placed_alone.get(project).copied();
        let ran_as = minutes.apps.get(&row.revision).and_then(|apps| ran_as(apps, project, row, whereabouts));
        let Some(environment) = ran_as.or_else(alone) else { continue };
        let app =
            asked.entry((project.clone(), environment)).or_insert_with(|| (vec![0; trend], vec![0; trend]));
        if let (Some(requests), Some(p95)) = (app.0.get_mut(i), app.1.get_mut(i)) {
            *requests = requests.saturating_add(row.totals.requests);
            *p95 = (*p95).max(row.totals.p95_us);
        }
        if let Some(cpu_ms) = row.totals.cpu_ms.filter(|_| i >= trend - sustained) {
            let app_used = used.entry((row.server.as_str(), project.clone(), environment)).or_default();
            *app_used = app_used.saturating_add(cpu_ms);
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
        let mut apps = apps_on(&server.id, whereabouts, minutes, &seen);
        let waits = |app: &AppLoad| pool.wait_for_memory.contains(&(app.project.clone(), app.environment));
        for app in apps.iter_mut().filter(|app| !app.spread && waits(app)) {
            app.movable = false;
            app.passed_over = app.passed_over.or(Some(PassedOver::WaitsForMemory));
        }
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

/// Whether `project`'s `environment` may spread (decision 0178): only a production that runs and anyone may reach, whose build
/// another server can get, not moving now.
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
    let kept = minutes.spread_nowhere.contains(project) || whereabouts.only_here(project, environment);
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
