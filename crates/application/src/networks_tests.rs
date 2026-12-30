//! `networks.rs`'s tests: networks made, changed and shown by the names people type, each team's apart.

use weft_adapter_fakes::{MemoryNetworks, MemoryProjects};
use weft_domain::{AccessPolicy, Firewall, FreezePolicy, ProjectId, RepoRef, Timestamp};
use weft_testkit::block_on;

use super::*;

fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

fn project(team_id: &str, id: &str, name: &str) -> Project {
    Project {
        id: ProjectId::parse(id).unwrap(),
        team: team(team_id),
        name: ProjectSlug::parse(name).unwrap(),
        repo: RepoRef::parse("acme/shop").unwrap(),
        root: None,
        access: AccessPolicy::default(),
        freeze: FreezePolicy::default(),
        memory: weft_domain::MemoryFigures::default(),
        firewall: Firewall::default(),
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

fn names(shown: &Shown) -> Vec<&str> {
    shown.projects.iter().map(ProjectSlug::as_str).collect()
}

/// The fakes, with `team_a`'s web and api and `team_b`'s admin.
fn stores() -> (MemoryNetworks, MemoryProjects) {
    let projects = MemoryProjects::default();
    for made in [
        project("team_a", "prj_web", "web"),
        project("team_a", "prj_api", "api"),
        project("team_b", "prj_admin", "admin"),
    ] {
        block_on(projects.create(made)).unwrap();
    }
    (MemoryNetworks::default(), projects)
}

#[test]
fn makes_a_network_and_shows_its_projects_by_name_in_order() {
    let (networks, projects) = stores();
    let use_case = Networks { networks: &networks, projects: &projects };
    let made = block_on(use_case.create(&team("team_a"), "shop")).unwrap();
    assert!(made.projects.is_empty());
    block_on(use_case.add(&team("team_a"), "shop", "web")).unwrap();
    let shown = block_on(use_case.add(&team("team_a"), "shop", "api")).unwrap();
    assert_eq!(names(&shown), ["api", "web"]);
    assert!(!shown.network.previews_reach_production);
    let listed = block_on(use_case.list(&team("team_a"))).unwrap();
    assert_eq!(listed, std::slice::from_ref(&shown));
    assert_eq!(block_on(use_case.show(&team("team_a"), "shop")).unwrap(), shown);
    let changed = block_on(use_case.previews_reach_production(&team("team_a"), "shop", true)).unwrap();
    assert!(changed.network.previews_reach_production);
    let left = block_on(use_case.remove(&team("team_a"), "shop", "web")).unwrap();
    assert_eq!(names(&left), ["api"]);
    assert!(block_on(use_case.delete(&team("team_a"), "shop")).unwrap());
    assert!(!block_on(use_case.delete(&team("team_a"), "shop")).unwrap(), "gone already");
    assert!(block_on(use_case.list(&team("team_a"))).unwrap().is_empty());
}

#[test]
fn says_what_it_cannot_find_or_make() {
    let (networks, projects) = stores();
    let use_case = Networks { networks: &networks, projects: &projects };
    let a = team("team_a");
    assert_eq!(
        block_on(use_case.show(&a, "shop")).unwrap_err().to_string(),
        "the team has no network named shop"
    );
    assert!(matches!(block_on(use_case.create(&a, "Shop!")), Err(NetworksError::Invalid(_))));
    block_on(use_case.create(&a, "shop")).unwrap();
    assert_eq!(
        block_on(use_case.create(&a, "shop")).unwrap_err().to_string(),
        "the team already has a network named shop"
    );
    assert_eq!(
        block_on(use_case.add(&a, "shop", "blog")).unwrap_err().to_string(),
        "the team has no project named blog"
    );
    assert!(matches!(block_on(use_case.add(&a, "shop", "Not A Name")), Err(NetworksError::NoProject(_))));
    assert!(matches!(block_on(use_case.add(&a, "cart", "web")), Err(NetworksError::NoNetwork(_))));
    assert!(matches!(
        block_on(use_case.previews_reach_production(&a, "cart", true)),
        Err(NetworksError::NoNetwork(_))
    ));
}

/// The attack: one team naming another's project, or reaching another's network by its name.
#[test]
fn never_reaches_another_teams_projects_or_networks() {
    let (networks, projects) = stores();
    let use_case = Networks { networks: &networks, projects: &projects };
    let (a, b) = (team("team_a"), team("team_b"));
    block_on(use_case.create(&a, "shop")).unwrap();
    assert!(
        matches!(block_on(use_case.add(&a, "shop", "admin")), Err(NetworksError::NoProject(_))),
        "team_b's admin is no project of team_a's"
    );
    assert!(matches!(block_on(use_case.show(&b, "shop")), Err(NetworksError::NoNetwork(_))));
    assert!(matches!(block_on(use_case.add(&b, "shop", "admin")), Err(NetworksError::NoNetwork(_))));
    assert!(!block_on(use_case.delete(&b, "shop")).unwrap());
    assert!(block_on(use_case.list(&b)).unwrap().is_empty());
    assert_eq!(block_on(use_case.list(&a)).unwrap().len(), 1, "team_a's network is still there");
}

#[test]
fn keeps_a_team_to_its_most_networks() {
    let (networks, projects) = stores();
    let use_case = Networks { networks: &networks, projects: &projects };
    for nth in 0..weft_domain::network::MAX_NETWORKS {
        block_on(use_case.create(&team("team_a"), &format!("net-{nth}"))).unwrap();
    }
    let refused = block_on(use_case.create(&team("team_a"), "one-more")).unwrap_err();
    assert_eq!(refused, NetworksError::TooMany);
    assert_eq!(refused.to_string(), "a team has at most 50 networks: delete one first");
}

#[test]
fn reads_on_and_off_as_people_write_them() {
    for on in ["on", "ON", " true ", "yes"] {
        assert_eq!(on_or_off(on), Some(true), "{on}");
    }
    for off in ["off", "False", "no"] {
        assert_eq!(on_or_off(off), Some(false), "{off}");
    }
    assert_eq!(on_or_off("maybe"), None);
}
