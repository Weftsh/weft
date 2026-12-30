//! The demo's projects, each as `projects.list` and `projects.get` show a real one.

use std::time::Duration;

use weft_contracts::{ProjectView, demo};
use weft_domain::{Project, ProjectId, ProjectSlug, RepoRef, TeamId, Timestamp};

use super::names::{self, PROJECTS, Sample};
use super::{build_logs, deployments};
use crate::config::DEFAULT_FREEZE_PREVIEWS_AFTER_MINUTES;
use crate::http::Failure;

/// How long before the newest deployment each project was made: before the oldest one of them all.
const MADE_BEFORE: Duration = Duration::from_secs(25 * 24 * 60 * 60);

pub(super) fn list(now: Timestamp) -> Vec<ProjectView> {
    PROJECTS.into_iter().filter_map(|sample| Some(view(&project(sample, now)?, now))).collect()
}

pub(super) fn one(name: &str, now: Timestamp) -> Result<ProjectView, Failure> {
    Ok(view(&called(name, now)?, now))
}

/// The project called `name`, as the domain has one.
pub(super) fn called(name: &str, now: Timestamp) -> Result<Project, Failure> {
    project(names::named(name)?, now).ok_or_else(|| names::unknown(name))
}

fn view(project: &Project, now: Timestamp) -> ProjectView {
    let freeze = Some(DEFAULT_FREEZE_PREVIEWS_AFTER_MINUTES * 60);
    let mut view = ProjectView::of(project, demo::APPS_DOMAIN, freeze);
    let deployments = deployments::of(project, now);
    view.production = deployments.iter().find(|deployment| deployment.production).cloned();
    view.newest = deployments.into_iter().next().filter(|newest| !newest.production);
    view
}

/// `None` were a sample's name, id or repository none that a project can have: a test finds all of them.
fn project(sample: &Sample, now: Timestamp) -> Option<Project> {
    Some(Project {
        id: ProjectId::parse(sample.id).ok()?,
        team: TeamId::demo(),
        name: ProjectSlug::parse(sample.name).ok()?,
        repo: RepoRef::parse(sample.repo).ok()?,
        root: None,
        access: weft_domain::AccessPolicy::default(),
        freeze: weft_domain::FreezePolicy::default(),
        memory: weft_domain::MemoryFigures::default(),
        firewall: weft_domain::Firewall::default(),
        production_branch: weft_domain::DEFAULT_PRODUCTION_BRANCH.to_owned(),
        branch_previews_enabled: true,
        auto_deploy: true,
        deploy_paths: Default::default(),
        worker_only: false,
        uptime_alerts_enabled: true,
        uptime_recovery_alerts: true,
        downtime_alert_delay_seconds: None,
        pause_alerts_during_deploy: None,
        build: weft_domain::ProjectBuild::default(),
        imported_from: None,
        stopped: None,
        stops: 0,
        created_at: build_logs::began(now).minus(MADE_BEFORE),
    })
}
