use super::*;
use crate::{EnvTarget, ProjectId, RepoRef, RevisionStatus, TeamId};

fn id(name: &str) -> RevisionId {
    RevisionId::parse(name).unwrap()
}

/// `shop`, stopped twice: it runs again, or it is stopped and `starts_with` is to start it.
fn shop(stopped: bool, starts_with: Option<&str>) -> Project {
    let stop = Stop {
        number: 2,
        by: "octocat".to_owned(),
        at: Timestamp::from_millis(5),
        starts_with: starts_with.map(id),
        waits: BTreeSet::new(),
    };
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
        build: Default::default(),
        imported_from: None,
        stopped: stopped.then_some(stop),
        stops: 2,
        created_at: Timestamp::from_millis(0),
    }
}

/// What `rev_1`, asked for after `stops` stops, is told.
fn told(project: &Project, stops: u64) -> Result<(), String> {
    let deploy = Revision {
        id: id("rev_1"),
        project: project.id.clone(),
        branch: "main".to_owned(),
        environment: EnvTarget::Production,
        promoted_from: None,
        stops,
        commit: None,
        commit_message: None,
        status: RevisionStatus::Building,
        failure: None,
        warnings: Vec::new(),
        running: None,
        smoke: None,
        github: None,
        created_at: Timestamp::from_millis(0),
        removed: None,
    };
    project.lets_go_live(&deploy).map_err(|why| why.to_string())
}

#[test]
fn a_deploy_from_before_a_stop_never_goes_live_also_after_a_start() {
    let why =
        "shop was stopped after this deploy was asked for, so it does not go live: deploy again to have it";
    // The last is noted as the one that starts it, which its number overrules.
    for project in [shop(false, None), shop(true, None), shop(true, Some("rev_2")), shop(true, Some("rev_1"))]
    {
        for stops in [0, 1] {
            assert_eq!(told(&project, stops), Err(why.to_owned()), "{:?}", project.stopped);
        }
    }
}

#[test]
fn while_it_is_stopped_only_the_deploy_that_starts_it_goes_live() {
    let why = "shop is stopped, and this deploy is not the one that starts it, so it does not go live: deploy again to \
               have it";
    for starts_with in [None, Some("rev_2")] {
        assert_eq!(told(&shop(true, starts_with), 2), Err(why.to_owned()), "{starts_with:?}");
    }
    assert_eq!(told(&shop(true, Some("rev_1")), 2), Ok(()));
}

#[test]
fn a_deploy_asked_for_since_the_last_stop_goes_live_once_it_runs_again() {
    assert_eq!(told(&shop(false, None), 2), Ok(()));
}

/// Whatever else would skip it: "auto-deploy is off" would send its team to a setting that brings nothing back.
#[test]
fn a_push_of_any_branch_is_skipped_while_its_project_is_stopped_and_that_is_the_first_reason() {
    let why = "it is stopped: `weft projects start shop` starts it";
    for on in [true, false] {
        let stopped = Project { auto_deploy: on, branch_previews_enabled: on, ..shop(true, None) };
        for branch in ["main", "cart"] {
            assert_eq!(stopped.push_skip_reason(branch).as_deref(), Some(why));
            assert!(!stopped.deploys_push_of(branch));
        }
    }
    assert!(shop(false, None).deploys_push_of("cart"), "started again");
}
