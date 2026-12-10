use std::collections::BTreeSet;

use weft_domain::network::NetworkName;
use weft_domain::{
    AccessPolicy, ProjectSlug, RepoRef, Revision, RevisionId, RevisionStatus, ServerId, TeamId, Timestamp,
};

use super::*;

const OURS: OurDomains<'static> = OurDomains { platform: "weft.app", previews: "weft.page" };

fn project(name: &str) -> Project {
    Project {
        id: ProjectId::parse(&format!("prj_{name}")).unwrap(),
        team: TeamId::parse("team_a").unwrap(),
        name: ProjectSlug::parse(name).unwrap(),
        repo: RepoRef::parse(&format!("acme/{name}")).unwrap(),
        root: None,
        access: AccessPolicy::default(),
        freeze: weft_domain::FreezePolicy::default(),
        firewall: weft_domain::Firewall::default(),
        production_branch: "main".to_owned(),
        build: Default::default(),
        created_at: Timestamp::from_millis(0),
    }
}

/// What `project` routes: the newest ready build of each of `branches` (`rev_<project>_<i>`), newest first, and the
/// revision production serves.
fn routed(project: &Project, branches: &[&str], live: Option<&str>) -> Routed {
    let ready: Vec<Revision> = branches
        .iter()
        .enumerate()
        .map(|(i, branch)| Revision {
            id: RevisionId::parse(&format!("rev_{}_{i}", project.name)).unwrap(),
            project: project.id.clone(),
            branch: (*branch).to_owned(),
            environment: EnvTarget::for_branch(branch, "main"),
            commit: None,
            status: RevisionStatus::Ready,
            failure: None,
            warnings: Vec::new(),
            running: None,
            smoke: None,
            github: None,
            created_at: Timestamp::from_millis(100 - i as u64),
        })
        .collect();
    let production = live.map(|id| RevisionId::parse(id).unwrap());
    Routed { project: project.id.clone(), production, ready }
}

fn network(name: &str, projects: &[&Project], previews_reach_production: bool) -> Network {
    Network {
        team: TeamId::parse("team_a").unwrap(),
        name: NetworkName::parse(name).unwrap(),
        projects: projects.iter().map(|p| p.id.clone()).collect::<BTreeSet<_>>(),
        previews_reach_production,
    }
}

fn placed(project: &Project, environment: EnvTarget, server: &str) -> Placement {
    Placement {
        project: project.id.clone(),
        environment,
        server: ServerId::parse(server).unwrap(),
        memory_mb: 256,
        placed_at: Timestamp::from_millis(0),
    }
}

/// One of the team's servers, at `address` with its router's `key` as its agent last said.
fn server(id: &str, address: Option<&str>, key: Option<&str>) -> ServerRecord {
    ServerRecord {
        id: ServerId::parse(id).unwrap(),
        team: TeamId::parse("team_a").unwrap(),
        agent_version: "0.3.0".to_owned(),
        first_seen: Timestamp::from_millis(0),
        last_seen: Timestamp::from_millis(0),
        memory_mb: Some(2048),
        cpus: Some(2),
        address: address.map(|a| a.parse().unwrap()),
        standing: weft_domain::Standing::Active,
        labels: BTreeSet::new(),
        updates_itself: false,
        router_down: false,
        edge_ready: false,
        builds_ahead: false,
        plain_processes: false,
        router_key: key.map(str::to_owned),
        offline_since: None,
    }
}

#[test]
fn says_nothing_of_calls_for_a_team_without_networks() {
    let web = project("web");
    assert_eq!(
        calls(std::slice::from_ref(&web), &[routed(&web, &["main"], Some("rev_web_0"))], &[], &[], &[], OURS),
        None
    );
}

#[test]
fn lists_each_app_of_the_projects_a_network_holds_once_with_where_it_runs_and_is_called() {
    let (web, api, admin) = (project("web"), project("api"), project("admin"));
    let projects = [web.clone(), api.clone(), admin.clone()];
    let lists = [
        routed(&web, &["feature/login", "main"], Some("rev_web_1")),
        routed(&api, &["main"], Some("rev_api_0")),
        routed(&admin, &["main"], Some("rev_admin_0")),
    ];
    let placements =
        [placed(&web, EnvTarget::Production, "srv_a"), placed(&web, EnvTarget::Preview, "srv_b")];
    let shop = network("shop", &[&web, &api], true);
    let calls = calls(&projects, &lists, &placements, &[shop], &[], OURS).unwrap();
    assert_eq!(calls.team, "team_a", "what a caller's claims name the team by");
    let names: Vec<_> = calls.projects.iter().map(|p| (p.id.as_str(), p.name.as_str())).collect();
    assert_eq!(names, [("prj_web", "web"), ("prj_api", "api"), ("prj_admin", "admin")], "for the hosts file");
    assert_eq!(calls.networks.len(), 1);
    assert_eq!(calls.networks[0].projects, ["prj_api", "prj_web"]);
    assert!(calls.networks[0].previews_reach_production);
    let apps: Vec<_> = calls
        .apps
        .iter()
        .map(|a| {
            (a.name.as_str(), a.environment, a.branch.as_deref(), a.server.as_deref(), a.host.as_deref())
        })
        .collect();
    assert_eq!(
        apps,
        [
            ("web", RouteEnvironment::Production, None, Some("srv_a"), Some("web.weft.app")),
            (
                "web",
                RouteEnvironment::Preview,
                Some("feature/login"),
                Some("srv_b"),
                Some("feature-login--web.weft.page")
            ),
            ("api", RouteEnvironment::Production, None, None, Some("api.weft.app")),
        ],
        "production's build is one app, called at production's name; admin is in no network"
    );
}

#[test]
fn a_build_of_the_production_branch_production_does_not_serve_calls_as_production_and_is_never_called() {
    let web = project("web");
    // Production rolled back to an older build of main: the newest runs as production too, at main's preview name.
    let list = routed(&web, &["main"], Some("rev_web_old"));
    let calls =
        calls(std::slice::from_ref(&web), &[list], &[], &[network("solo", &[&web], false)], &[], OURS)
            .unwrap();
    let newer = calls.apps.iter().find(|app| app.revision == "rev_web_0").unwrap();
    assert_eq!((newer.environment, newer.host.as_deref()), (RouteEnvironment::Production, None));
    let live = calls.apps.iter().find(|app| app.revision == "rev_web_old").unwrap();
    assert_eq!(live.host.as_deref(), Some("web.weft.app"));
}

#[test]
fn lists_the_servers_its_apps_run_on_that_said_where_their_router_is_and_its_key() {
    let (web, api, admin) = (project("web"), project("api"), project("admin"));
    let projects = [web.clone(), api.clone(), admin.clone()];
    let lists = [
        routed(&web, &["main"], Some("rev_web_0")),
        routed(&api, &["main"], Some("rev_api_0")),
        routed(&admin, &["main"], Some("rev_admin_0")),
    ];
    let placements = [
        placed(&web, EnvTarget::Production, "srv_a"),
        placed(&api, EnvTarget::Production, "srv_b"),
        placed(&admin, EnvTarget::Production, "srv_c"),
    ];
    let key = |n: u8| format!("ed25519:{}", format!("{n:02x}").repeat(32));
    let servers = [
        server("srv_a", Some("203.0.113.1"), Some(&key(1))),
        server("srv_b", Some("203.0.113.2"), None),
        server("srv_c", Some("203.0.113.3"), Some(&key(3))),
        server("srv_d", Some("203.0.113.4"), Some(&key(4))),
    ];
    let shop = network("shop", &[&web, &api], false);
    let calls = calls(&projects, &lists, &placements, &[shop], &servers, OURS).unwrap();
    let listed: Vec<_> =
        calls.servers.iter().map(|s| (s.id.as_str(), s.address.to_string(), s.router_key.clone())).collect();
    assert_eq!(
        listed,
        [("srv_a", "203.0.113.1".to_owned(), key(1))],
        "srv_b's agent never said its key, srv_c runs only admin, in no network, and srv_d runs nothing"
    );
}
