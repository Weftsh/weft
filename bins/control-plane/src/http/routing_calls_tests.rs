use std::collections::BTreeSet;

use weft_domain::network::NetworkName;
use weft_domain::{Revision, RevisionId, RevisionStatus, ServerId, SpreadPhase, TeamId, Timestamp};

use super::*;
use crate::fixtures::project;

/// A second after every server here first called.
const NOW: Timestamp = Timestamp::from_millis(1_000);

const OURS: OurDomains<'static> = OurDomains { platform: "weft.app", previews: "weft.page" };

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
            commit_message: None,
            status: RevisionStatus::Ready,
            failure: None,
            warnings: Vec::new(),
            running: None,
            smoke: None,
            github: None,
            promoted_from: None,
            stops: 0,
            removed: None,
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
    let mut report = weft_domain::AgentReport::new("0.3.0", Some(2048));
    report.cpus = Some(2);
    report.address = address.map(|a| a.parse().unwrap());
    report.router_key = key.map(str::to_owned);
    let (id, team) = (ServerId::parse(id).unwrap(), TeamId::parse("team_a").unwrap());
    ServerRecord {
        labels: BTreeSet::new(),
        ..ServerRecord::new(id, team, &report, Timestamp::from_millis(0))
    }
}

#[test]
fn says_nothing_of_calls_for_a_team_without_networks() {
    let web = project("web");
    assert_eq!(
        calls(
            std::slice::from_ref(&web),
            &[routed(&web, &["main"], Some("rev_web_0"))],
            Places::default(),
            &[],
            (&[], NOW),
            OURS
        ),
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
    let calls = calls(
        &projects,
        &lists,
        Places { placements: &placements, ..Places::default() },
        &[shop],
        (&[], NOW),
        OURS,
    )
    .unwrap();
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
            ("web", RouteEnvironment::Production, None, Some("srv_a"), Some("web-webatirc.weft.app")),
            (
                "web",
                RouteEnvironment::Preview,
                Some("feature/login"),
                Some("srv_b"),
                Some("feature-login--web-webatirc.weft.page")
            ),
            ("api", RouteEnvironment::Production, None, None, Some("api-api02863.weft.app")),
        ],
        "production's build is one app, called at production's name; admin is in no network"
    );
}

/// web in a network with api: its production on srv_a, its preview of feature/login on srv_b.
fn listed(moving: &[Move], spreads: &[Spread]) -> Calls {
    let (web, api) = (project("web"), project("api"));
    let lists = [
        routed(&web, &["feature/login", "main"], Some("rev_web_1")),
        routed(&api, &["main"], Some("rev_api_0")),
    ];
    let placements =
        [placed(&web, EnvTarget::Production, "srv_a"), placed(&web, EnvTarget::Preview, "srv_b")];
    let shop = network("shop", &[&web, &api], false);
    let key = |n: u8| format!("ed25519:{}", format!("{n:02x}").repeat(32));
    let servers: Vec<ServerRecord> = (1..=5u8)
        .zip(["srv_a", "srv_b", "srv_c", "srv_d", "srv_e"])
        .map(|(n, id)| server(id, Some(&format!("203.0.113.{n}")), Some(&key(n))))
        .collect();
    let places = Places { placements: &placements, moving, spreads };
    calls(&[web, api], &lists, places, &[shop], (&servers, NOW), OURS).unwrap()
}

/// Where each of web's apps may call from, its home first, and the servers whose keys the table lists.
fn callers(calls: &Calls) -> (Vec<Vec<&str>>, Vec<&str>) {
    let web = calls.apps.iter().filter(|app| app.name == "web");
    let from = web.map(|app| app.server.iter().chain(&app.also_on).map(String::as_str).collect());
    (from.collect(), calls.servers.iter().map(|server| server.id.as_str()).collect())
}

fn spread(project: &str, server: &str, phase: SpreadPhase) -> Spread {
    let (server, team) = (ServerId::parse(server).unwrap(), TeamId::parse("team_a").unwrap());
    let project = ProjectId::parse(project).unwrap();
    let made_at = Timestamp::from_millis(0);
    Spread { team, project, server, memory_mb: 256, phase, made_at, left_at: None }
}

#[test]
fn a_spreads_server_may_call_as_the_production_it_runs_in_every_phase_and_as_no_other_app() {
    let model = include_str!("../../../../specs/tla/SpreadCallers.tla");
    for rule in [
        "[] OTHER -> {t.home} \\cup OfMove(t) \\cup OfSpread(t)",
        "Ends(t) == IF t.stage = \"none\" THEN {} ELSE {A, B}",
    ] {
        assert!(model.contains(rule), "the model says otherwise: {rule}");
    }
    for phase in SpreadPhase::ALL {
        let calls = listed(&[], &[spread("prj_web", "srv_c", phase), spread("prj_admin", "srv_d", phase)]);
        let (from, keys) = callers(&calls);
        let expected = if phase.runs() {
            (vec![vec!["srv_a", "srv_c"], vec!["srv_b"]], vec!["srv_a", "srv_b", "srv_c"])
        } else {
            (vec![vec!["srv_a"], vec!["srv_b"]], vec!["srv_a", "srv_b"])
        };
        assert_eq!((from, keys), expected, "{phase:?}");
    }
}

#[test]
fn both_ends_of_a_move_may_call_as_the_app_that_moves_and_as_no_other() {
    for (environment, production, preview) in [
        (EnvTarget::Production, vec!["srv_a", "srv_d", "srv_e"], vec!["srv_b"]),
        (EnvTarget::Preview, vec!["srv_a"], vec!["srv_b", "srv_d", "srv_e"]),
    ] {
        let [from, to] = ["srv_d", "srv_e"].map(|id| ServerId::parse(id).unwrap());
        let web = placed(&project("web"), environment, "srv_d");
        let id = weft_domain::MoveId::parse("mov_1").unwrap();
        let moving = Move {
            id,
            team: TeamId::parse("team_a").unwrap(),
            project: web.project,
            environment,
            from,
            to,
            memory_mb: 256,
            phase: weft_domain::MovePhase::Booked,
            cause: weft_domain::MoveCause::Drain,
            booked_at: NOW,
            changed_at: NOW,
            names_at: None,
            led_at: None,
            why: None,
        };
        let calls = listed(&[moving], &[]);
        assert_eq!(callers(&calls).0, [production, preview], "{environment:?}");
        assert_eq!(callers(&calls).1, ["srv_a", "srv_b", "srv_d", "srv_e"], "{environment:?}");
    }
}

#[test]
fn a_build_of_the_production_branch_production_does_not_serve_calls_as_production_and_is_never_called() {
    let web = project("web");
    // Production rolled back to an older build of main: the newest runs as production too, at main's preview name.
    let list = routed(&web, &["main"], Some("rev_web_old"));
    let calls = calls(
        std::slice::from_ref(&web),
        &[list],
        Places::default(),
        &[network("solo", &[&web], false)],
        (&[], NOW),
        OURS,
    )
    .unwrap();
    let newer = calls.apps.iter().find(|app| app.revision == "rev_web_0").unwrap();
    assert_eq!((newer.environment, newer.host.as_deref()), (RouteEnvironment::Production, None));
    let live = calls.apps.iter().find(|app| app.revision == "rev_web_old").unwrap();
    assert_eq!(live.host.as_deref(), Some("web-webatirc.weft.app"));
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
    let calls = calls(
        &projects,
        &lists,
        Places { placements: &placements, ..Places::default() },
        &[shop],
        (&servers, NOW),
        OURS,
    )
    .unwrap();
    let listed: Vec<_> =
        calls.servers.iter().map(|s| (s.id.as_str(), s.address.to_string(), s.router_key.clone())).collect();
    assert_eq!(
        listed,
        [("srv_a", "203.0.113.1".to_owned(), key(1))],
        "srv_b's agent never said its key, srv_c runs only admin, in no network, and srv_d runs nothing"
    );
}

/// Two servers each in a private network of its own may both be 10.0.0.2: both are listed, since each proves who calls
/// by its own key, and the one a router finds by the address is the one that was there first; neither, where that one
/// has no key.
#[test]
fn lists_the_server_that_was_at_an_address_first_before_another_that_says_it() {
    let (web, api) = (project("web"), project("api"));
    let projects = [web.clone(), api.clone()];
    let lists = [routed(&web, &["main"], Some("rev_web_0")), routed(&api, &["main"], Some("rev_api_0"))];
    let placements =
        [placed(&web, EnvTarget::Production, "srv_a"), placed(&api, EnvTarget::Production, "srv_b")];
    let key = |n: u8| format!("ed25519:{}", format!("{n:02x}").repeat(32));
    let listed = |first_key: Option<&str>| -> Vec<String> {
        let mut later = server("srv_a", Some("10.0.0.2"), Some(&key(1)));
        later.held.address = later.address.map(|address| (address, NOW));
        let servers = [later, server("srv_b", Some("10.0.0.2"), first_key)];
        let shop = network("shop", &[&web, &api], false);
        let calls = calls(
            &projects,
            &lists,
            Places { placements: &placements, ..Places::default() },
            &[shop],
            (&servers, NOW),
            OURS,
        )
        .unwrap();
        calls.servers.into_iter().map(|server| server.id).collect()
    };
    assert_eq!(listed(Some(&key(2))), ["srv_b", "srv_a"]);
    assert_eq!(listed(None), Vec::<String>::new());
}
