use std::collections::BTreeSet;

use weft_domain::{
    CloudKind, JobId, JobKind, Lease, MemoryFigure, MemoryFigures, RepoRef, RevisionId, ServerLabel, Spread,
    SpreadPhase, TeamId,
};

use super::*;

const NOW: Timestamp = Timestamp::from_millis(10_000_000);

/// How many servers Weft may make in the team's cloud account.
const LIMIT: u32 = 2;

/// A server of the team's with `memory_mb`, taking the apps `labels` name, its agent last heard `ago_ms` ago.
fn record(id: &str, memory_mb: u64, labels: &[&str], ago_ms: u64) -> ServerRecord {
    ServerRecord {
        id: ServerId::parse(id).unwrap(),
        team: TeamId::first(),
        agent_version: "0.1.0".to_owned(),
        first_seen: Timestamp::from_millis(0),
        last_seen: Timestamp::from_millis(NOW.as_millis() - ago_ms),
        memory_mb: Some(memory_mb),
        cpus: None,
        arch: None,
        address: None,
        standing: Standing::Active,
        labels: labels.iter().map(|l| ServerLabel::parse(l).unwrap()).collect::<BTreeSet<_>>(),
        updates_itself: false,
        router_down: false,
        edge_ready: false,
        edge_address: None,
        builds_ahead: false,
        plain_processes: false,
        takes_spreads: false,
        takes_memory: false,
        runs_services: false,
        services_mb: 0,
        router_key: None,
        held: Default::default(),
        offline_since: None,
        bucket_away: None,
        router_version: None,
    }
}

/// shop's production, setting aside `memory_mb` on `server`.
fn shop_on(server: &str, memory_mb: u64) -> Placement {
    Placement {
        project: ProjectId::parse("shop").unwrap(),
        environment: EnvTarget::Production,
        server: ServerId::parse(server).unwrap(),
        memory_mb,
        placed_at: Timestamp::from_millis(0),
    }
}

/// shop's production spread to `server`, setting aside `memory_mb` there, `phase` there.
fn shop_spread(server: &str, memory_mb: u64, phase: SpreadPhase) -> Spread {
    Spread {
        team: TeamId::first(),
        project: ProjectId::parse("shop").unwrap(),
        server: ServerId::parse(server).unwrap(),
        memory_mb,
        phase,
        made_at: Timestamp::from_millis(0),
        left_at: None,
    }
}

/// The pool where srv_dead, quiet a minute, holds shop and `others` are online: how much memory waits for a server
/// with shop counted as stranded there, and without.
fn waiting_mb(others: &[ServerRecord], shop_mb: u64) -> (u64, u64) {
    let mut records = vec![record("srv_dead", 4096, &["prod", "preview"], 60_000)];
    records.extend_from_slice(others);
    let stranded = [shop_on("srv_dead", shop_mb)];
    let whereabouts = Whereabouts { placements: stranded.to_vec(), ..Whereabouts::default() };
    let pool = |waiting| pool_of(LIMIT, &[], &records, &whereabouts, None, waiting, NOW).waiting_mb;
    (pool(Waiting { stranded: &stranded, ..Waiting::default() }), pool(Waiting::default()))
}

#[test]
fn counts_a_failed_servers_app_that_no_server_takes_as_waiting_for_a_server() {
    // srv_previews has room, so the pool has its warm spare, but takes no production app.
    let previews_only = record("srv_previews", 4096, &["preview"], 0);
    assert_eq!(waiting_mb(&[previews_only], 512), (512, 0));
}

#[test]
fn counts_a_stranded_app_by_the_memory_it_sets_aside() {
    let small = record("srv_small", 500, &["prod", "preview"], 0);
    assert_eq!(waiting_mb(&[small], 2048), (2048, 0));
}

/// The next failover pass starts it there with less (decision 0257), so it waits for no server. The room it takes is what
/// it gets.
#[test]
fn counts_no_stranded_app_a_server_has_room_for_with_the_default() {
    for takes_memory in [true, false] {
        let small = ServerRecord { takes_memory, ..record("srv_small", 700, &["prod"], 0) };
        assert_eq!(waiting_mb(std::slice::from_ref(&small), 2048), (0, 0), "{takes_memory}");
        let records = [record("srv_dead", 4096, &["prod"], 60_000), small];
        let stranded = [shop_on("srv_dead", 2048)];
        let beside_a_new_one = pool_with(&records, &stranded, &new_productions(1), &stranded);
        assert_eq!(beside_a_new_one.waiting_mb, 512, "188 MB are left for the new app");
    }
}

#[test]
fn counts_no_stranded_app_a_server_of_the_pool_has_room_for() {
    let roomy = record("srv_roomy", 4096, &["prod", "preview"], 0);
    assert_eq!(waiting_mb(&[roomy], 512), (0, 0), "the next failover pass starts it there");
}

/// A spread holds its room and keeps its server from being destroyed until it is gone (decision 0178), even on a
/// draining server, where it still leaves.
#[test]
fn counts_a_spread_as_one_of_its_servers_apps_holding_its_room() {
    let draining = ServerRecord { standing: Standing::Draining, ..record("srv_b", 2048, &["prod"], 0) };
    let records = [record("srv_a", 2048, &["prod"], 0), draining];
    let made = [CloudServer {
        id: ServerId::parse("srv_b").unwrap(),
        team: TeamId::first(),
        kind: CloudKind::Hetzner,
        machine: weft_domain::MachineId::parse("1").ok(),
        region: "fsn1".to_owned(),
        created_at: Timestamp::from_millis(0),
        size: None,
        price: None,
    }];
    let whereabouts = Whereabouts {
        placements: vec![shop_on("srv_a", 768)],
        spreads: vec![shop_spread("srv_b", 768, SpreadPhase::Leaving)],
        ..Whereabouts::default()
    };
    let pool = pool_of(LIMIT, &made, &records, &whereabouts, None, Waiting::default(), NOW);
    let srv_b = pool.servers.iter().find(|s| s.id.as_str() == "srv_b").unwrap();
    assert_eq!((srv_b.apps, srv_b.memory_reserved_mb), (1, 768));
    let decided = weft_domain::autoscale::decide(&weft_domain::ScalingPolicy::default(), &pool, None, NOW);
    assert!(
        !matches!(decided, weft_domain::Scaling::Destroy(_)),
        "it still serves what reaches it: {decided:?}"
    );
}

#[test]
fn a_server_takes_memory_figures_where_its_agent_does() {
    let newer = ServerRecord { takes_memory: true, ..record("srv_new", 4096, &["prod"], 0) };
    let records = [newer, record("srv_old", 4096, &["prod"], 0)];
    let pool = pool_of(3, &[], &records, &Whereabouts::default(), None, Waiting::default(), NOW);
    let taking: Vec<_> = pool.servers.iter().map(|s| (s.id.as_str(), s.takes_memory)).collect();
    assert_eq!(taking, [("srv_new", true), ("srv_old", false)]);
}

/// A server takes spreads where its agent says it does and it takes productions (decision 0178), and the pool holds
/// the spreads on its servers, not one on a server that has gone quiet.
#[test]
fn a_server_takes_spreads_where_its_agent_does_and_it_takes_productions() {
    let taking = |id, labels: &[&str], ago_ms| ServerRecord {
        takes_spreads: true,
        takes_memory: false,
        runs_services: false,
        services_mb: 0,
        ..record(id, 2048, labels, ago_ms)
    };
    let records = [
        taking("srv_a", &["prod"], 0),
        taking("srv_previews", &["preview"], 0),
        record("srv_old", 2048, &["prod"], 0),
        taking("srv_quiet", &["prod"], 60_000),
    ];
    let whereabouts = Whereabouts {
        placements: vec![shop_on("srv_old", 512)],
        spreads: vec![
            shop_spread("srv_a", 512, SpreadPhase::Serving),
            shop_spread("srv_quiet", 512, SpreadPhase::Serving),
        ],
        ..Whereabouts::default()
    };
    let pool = pool_of(LIMIT, &[], &records, &whereabouts, None, Waiting::default(), NOW);
    let taking: Vec<&str> = pool.servers.iter().filter(|s| s.takes_spreads).map(|s| s.id.as_str()).collect();
    assert_eq!(
        taking,
        ["srv_a"],
        "srv_previews takes no production, and srv_old's agent says nothing of spreads"
    );
    let spreads: Vec<&str> = pool.spreads.iter().map(|s| s.server.as_str()).collect();
    assert_eq!(spreads, ["srv_a"], "srv_quiet is out of the pool, and its spread with it");
}

/// An app moves only to a server its labels let take it (decision 0093): the pool says each server's, as its team set
/// them.
#[test]
fn the_pool_says_what_each_server_is_labelled_for() {
    let records = [record("srv_a", 2048, &["prod", "build"], 0), record("srv_b", 2048, &["preview"], 0)];
    let pool = pool_of(LIMIT, &[], &records, &Whereabouts::default(), None, Waiting::default(), NOW);
    let labels: Vec<_> = pool.servers.iter().map(|s| s.labels.clone()).collect();
    assert_eq!(labels, records.map(|r| r.labels));
}

/// A deploy of `project`'s production, or its previews, that waits for a server.
fn deploy(project: &str, environment: EnvTarget, revision: &str) -> Job {
    let kind = JobKind::Build {
        project: ProjectId::parse(project).unwrap(),
        revision: RevisionId::parse(revision).unwrap(),
        repo: RepoRef::parse("acme/shop").unwrap(),
        branch: "main".to_owned(),
        environment,
        commit: None,
        root: None,
        pushed: false,
        again: None,
        ahead: false,
    };
    Job {
        id: JobId::parse(&format!("job_{revision}")).unwrap(),
        kind,
        lease: Lease::new(3, 10),
        created_at: NOW,
    }
}

/// `count` new projects, each with a deploy of its production waiting.
fn new_productions(count: usize) -> Vec<Job> {
    (1..=count).map(|n| deploy(&format!("new{n}"), EnvTarget::Production, &format!("rev_{n}"))).collect()
}

/// The pool of `records` where `placements` are and `jobs` and `stranded` wait.
fn pool_with(
    records: &[ServerRecord],
    placements: &[Placement],
    jobs: &[Job],
    stranded: &[Placement],
) -> Pool {
    let whereabouts = Whereabouts { placements: placements.to_vec(), ..Whereabouts::default() };
    let waiting = Waiting { jobs, stranded, ..Waiting::default() };
    pool_of(LIMIT, &[], records, &whereabouts, None, waiting, NOW)
}

#[test]
fn new_apps_that_fit_one_by_one_and_not_together_wait_for_a_server() {
    let two_fit = [record("srv_a", 1200, &["prod"], 0)];
    let pool = pool_with(&two_fit, &[], &new_productions(3), &[]);
    assert_eq!(pool.waiting_mb, 512, "the third has no room beside the other two");
    let reserved: Vec<u64> = pool.servers.iter().map(|s| s.memory_reserved_mb).collect();
    assert_eq!(reserved, [0], "fitting them sets nothing aside: none is placed yet");
}

#[test]
fn new_apps_that_fit_together_wait_for_no_server() {
    let on_one = [record("srv_a", 1536, &["prod"], 0)];
    let over_two = [record("srv_a", 1024, &["prod"], 0), record("srv_b", 600, &["prod"], 0)];
    for records in [&on_one[..], &over_two[..]] {
        assert_eq!(pool_with(records, &[], &new_productions(3), &[]).waiting_mb, 0, "{records:?}");
    }
}

/// The app whose visitors are waiting takes the room there is. They set aside different amounts, so what is left says
/// which of them waits.
#[test]
fn a_failed_servers_app_takes_the_room_before_a_new_one() {
    let records = [record("srv_dead", 4096, &["prod"], 60_000), record("srv_a", 1000, &["prod"], 0)];
    let stranded = [shop_on("srv_dead", 900)];
    let pool = pool_with(&records, &stranded, &new_productions(1), &stranded);
    assert_eq!(pool.waiting_mb, 512, "the new app waits, not shop's 900 MB");
}

/// With room for either alone, the older deploy's app has it.
#[test]
fn new_apps_take_the_room_oldest_deploy_first() {
    let records = [record("srv_a", 600, &["prod", "preview"], 0)];
    let production = deploy("blog", EnvTarget::Production, "rev_1");
    let preview = deploy("docs", EnvTarget::Preview, "rev_2");
    let waiting = |jobs: &[Job]| pool_with(&records, &[], jobs, &[]).waiting_mb;
    assert_eq!(waiting(&[production.clone(), preview.clone()]), 256, "the preview came second");
    assert_eq!(waiting(&[preview, production]), 512, "the production came second");
}

#[test]
fn a_preview_takes_no_room_on_a_server_that_takes_only_productions() {
    let records = [record("srv_a", 600, &["prod"], 0)];
    let jobs = [deploy("docs", EnvTarget::Preview, "rev_1"), deploy("blog", EnvTarget::Production, "rev_2")];
    assert_eq!(pool_with(&records, &[], &jobs, &[]).waiting_mb, 256, "the production has its room");
}

#[test]
fn two_deploys_of_one_new_app_count_once() {
    let twice =
        [deploy("blog", EnvTarget::Production, "rev_1"), deploy("blog", EnvTarget::Production, "rev_2")];
    let room_for_one = [record("srv_a", 600, &["prod"], 0)];
    assert_eq!(pool_with(&room_for_one, &[], &twice, &[]).waiting_mb, 0, "one app, and it fits");
    let no_room = [record("srv_a", 100, &["prod"], 0)];
    assert_eq!(pool_with(&no_room, &[], &twice, &[]).waiting_mb, 512, "one app's memory, not two");
}

/// The next deploy of an app that has a server is built there. And what a failover pass left on a failed server may have
/// a server by the time the autoscaler looks: it sets its memory aside there already.
#[test]
fn an_app_that_has_a_server_takes_no_room_from_those_that_wait() {
    let records = [record("srv_dead", 4096, &["prod"], 60_000), record("srv_a", 1100, &["prod"], 0)];
    let placed = [shop_on("srv_a", 512)];
    let jobs =
        [deploy("shop", EnvTarget::Production, "rev_1"), deploy("blog", EnvTarget::Production, "rev_2")];
    assert_eq!(pool_with(&records, &placed, &jobs, &[shop_on("srv_dead", 512)]).waiting_mb, 0);
}

/// A project that says how much memory its production gets, and nothing for its previews.
fn project_with(id: &str, production: &str) -> Project {
    let production = MemoryFigure::parse(production).unwrap();
    let memory = MemoryFigures { production, ..MemoryFigures::default() };
    Project { memory, ..weft_testkit::project_store::project(id, "team_a", id) }
}

/// How much memory waits for a server where `count` new productions of `figure` do, and the one server has `free_mb` and
/// an agent that takes figures or one that does not.
fn productions_waiting_mb(count: usize, figure: &str, free_mb: u64, takes_memory: bool) -> u64 {
    let jobs = new_productions(count);
    let projects: Vec<Project> = (1..=count).map(|n| project_with(&format!("new{n}"), figure)).collect();
    let records = [ServerRecord { takes_memory, ..record("srv_a", free_mb, &["prod"], 0) }];
    let waiting = Waiting { jobs: &jobs, projects: &projects, ..Waiting::default() };
    pool_of(LIMIT, &[], &records, &Whereabouts::default(), None, waiting, NOW).waiting_mb
}

/// Decision 0257: what it takes is what placement would set aside for it there. One that finds no room counts with its
/// own figure, since a server Weft makes has an agent that takes figures.
#[test]
fn a_new_app_takes_what_it_needs_on_its_server_and_waits_with_its_own_figure() {
    for (count, figure, free_mb, takes_memory, waiting_mb, why) in [
        (2, "128", 256, true, 0, "both fit with their figure"),
        (2, "128", 600, false, 128, "the first takes 512 on an older agent, and the second waits"),
        (1, "2048", 700, true, 2048, "no room for its figure"),
        (1, "2048", 700, false, 0, "an older agent gives it 512"),
    ] {
        assert_eq!(productions_waiting_mb(count, figure, free_mb, takes_memory), waiting_mb, "{why}");
    }
}

#[test]
fn a_figure_for_production_leaves_a_waiting_preview_the_default() {
    let jobs = [deploy("shop", EnvTarget::Preview, "rev_1")];
    let projects = [project_with("shop", "2048")];
    let waiting = Waiting { jobs: &jobs, projects: &projects, ..Waiting::default() };
    let pool = pool_of(LIMIT, &[], &[], &Whereabouts::default(), None, waiting, NOW);
    assert_eq!(pool.waiting_mb, 256);
}

#[path = "pool_grown_tests.rs"]
mod grown;
#[path = "pool_services_tests.rs"]
mod services;
#[path = "pool_sizes_tests.rs"]
mod sizes;

#[test]
fn counts_what_a_servers_services_hold_as_set_aside_and_makes_a_server_for_the_app_that_finds_no_room() {
    let served = ServerRecord { services_mb: 512, ..record("srv_a", 2048, &["prod"], 0) };
    let without = record("srv_b", 2048, &["prod"], 0);
    // Three fit beside the service, and four on the server without one.
    let pool = pool_with(&[served.clone(), without], &[], &new_productions(8), &[]);
    let reserved: Vec<u64> = pool.servers.iter().map(|s| s.memory_reserved_mb).collect();
    assert_eq!((reserved, pool.waiting_mb), (vec![512, 0], 512));
    assert_eq!(pool_with(&[served], &[], &new_productions(3), &[]).waiting_mb, 0);
}
