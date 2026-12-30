//! Which deployments are said to be held to production's settings.

use weft_domain::{ProjectId, ProjectSlug, RepoRef, RevisionId, TeamId};

use super::*;

fn shop() -> Project {
    Project {
        id: ProjectId::parse("prj_1").unwrap(),
        team: TeamId::parse("team_a").unwrap(),
        name: ProjectSlug::parse("shop").unwrap(),
        repo: RepoRef::parse("acme/shop").unwrap(),
        root: None,
        access: Default::default(),
        freeze: Default::default(),
        memory: Default::default(),
        firewall: Default::default(),
        production_branch: "main".to_owned(),
        branch_previews_enabled: true,
        auto_deploy: true,
        deploy_paths: Default::default(),
        worker_only: false,
        uptime_alerts_enabled: true,
        uptime_recovery_alerts: true,
        downtime_alert_delay_seconds: None,
        pause_alerts_during_deploy: None,
        imported_from: None,
        stopped: None,
        stops: 0,
        build: Default::default(),
        created_at: Timestamp::from_millis(0),
    }
}

/// What the wire says of a build of `branch`, which production points at or not: `production`, `runs_as_production`.
fn said(branch: &str, production: bool) -> (serde_json::Value, Option<serde_json::Value>) {
    let revision = Revision {
        id: RevisionId::parse("rev_1").unwrap(),
        project: ProjectId::parse("prj_1").unwrap(),
        branch: branch.to_owned(),
        environment: EnvTarget::for_branch(branch, "main"),
        promoted_from: None,
        stops: 0,
        commit: None,
        commit_message: None,
        status: RevisionStatus::Ready,
        failure: None,
        warnings: Vec::new(),
        running: None,
        smoke: None,
        github: None,
        created_at: Timestamp::from_millis(0),
        removed: None,
    };
    let domains = Domains { platform: "weft.test".to_owned(), previews: "preview.weft.test".to_owned() };
    let view = DeploymentView::of(&shop(), &revision, production, &domains);
    let view = serde_json::to_value(view).unwrap();
    (view["production"].clone(), view.get("runs_as_production").cloned())
}

#[test]
fn a_build_of_productions_branch_is_held_as_production_while_production_serves_it() {
    assert_eq!(said("main", true), (true.into(), Some(true.into())));
}

#[test]
fn a_build_of_productions_branch_that_a_rollback_left_is_still_held_as_production() {
    assert_eq!(said("main", false), (false.into(), Some(true.into())));
}

#[test]
fn a_branchs_preview_is_not_held_as_production_and_nothing_is_said_of_it() {
    assert_eq!(said("feature/login", false), (false.into(), None));
}

#[test]
fn a_preview_that_production_serves_itself_is_held_as_production() {
    assert_eq!(said("feature/login", true), (true.into(), Some(true.into())));
}
