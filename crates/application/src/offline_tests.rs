use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::Poll;
use std::time::Duration;

use weft_adapter_fakes::{ManualClock, MemoryActivity, MemoryRollouts, MemoryServers};
use weft_domain::{AgentReport, EnvTarget, Found, Placement, ProjectId, ServerId, TeamId};
use weft_testkit::block_on;

use super::*;

fn id(text: &str) -> ServerId {
    ServerId::parse(text).unwrap()
}

/// The servers' routers, by the URL the control plane asks each at: those named answer, the rest are gone.
struct Routers(BTreeSet<&'static str>);

impl UptimeProbe for Routers {
    async fn check(&self, url: &str) -> Found {
        match self.0.contains(url) {
            true => Found::Answered { status: 404, took_ms: 3 },
            false => Found::Failed { why: "connection refused".to_owned(), took_ms: 1 },
        }
    }
}

/// Every router answers: servers only cut off from the control plane.
fn answering() -> Routers {
    Routers(["http://203.0.113.1/", "http://203.0.113.2/"].into())
}

/// `server` calls in, reached at 203.0.113.<n> for srv_a and srv_b.
fn call(store: &MemoryServers, clock: &ManualClock, server: &str, team: &TeamId) {
    let mut report = AgentReport::new("0.1.0", Some(2048));
    report.address = match server {
        "srv_a" => Some([203, 0, 113, 1].into()),
        "srv_b" => Some([203, 0, 113, 2].into()),
        _ => None,
    };
    assert!(block_on(store.seen(&id(server), team, &report, clock.now())).unwrap());
}

fn shop_on(server: &str, clock: &ManualClock) -> Placement {
    Placement {
        project: ProjectId::parse("prj_shop").unwrap(),
        environment: EnvTarget::Production,
        server: id(server),
        memory_mb: 512,
        placed_at: clock.now(),
    }
}

fn whats(told: &[Told]) -> Vec<(String, String)> {
    told.iter().map(|t| (t.entry.team.to_string(), t.entry.what.clone())).collect()
}

#[test]
fn tells_each_team_once_its_server_goes_offline_and_once_it_is_back() {
    let (store, activity, clock) = (MemoryServers::default(), MemoryActivity::default(), ManualClock::at(0));
    let (ours, theirs) = (TeamId::first(), TeamId::parse("team_b").unwrap());
    call(&store, &clock, "srv_a", &ours);
    call(&store, &clock, "srv_b", &theirs);
    let offline = Offline {
        servers: &store,
        activity: &activity,
        probe: &answering(),
        clock: &clock,
        rollouts: &MemoryRollouts::default(),
    };
    assert_eq!(block_on(offline.look(core::future::ready)).unwrap().told, [], "both online");
    clock.advance(Duration::from_secs(150));
    call(&store, &clock, "srv_b", &theirs);
    clock.advance(Duration::from_secs(30));
    let told = block_on(offline.look(core::future::ready)).unwrap().told;
    let gone =
        "srv_a went offline: its apps keep serving as they were, and deploys to it wait until it is back";
    assert_eq!(whats(&told), [(ours.to_string(), gone.to_owned())], "srv_b called 30 s ago");
    assert_eq!((told[0].server.as_str(), told[0].tell), ("srv_a", Tell::WentOffline));
    assert_eq!(told[0].entry.why, "its agent has not called for 3 minutes");
    assert_eq!((told[0].entry.by.as_str(), told[0].entry.done), (WATCHER, true));
    assert_eq!(block_on(offline.look(core::future::ready)).unwrap().told, [], "srv_a was told already");
    clock.advance(Duration::from_secs(60));
    let told = block_on(offline.look(core::future::ready)).unwrap().told;
    assert_eq!(whats(&told).len(), 1, "srv_b now");
    assert_eq!(told[0].entry.team, theirs, "each team hears of its own server");
    clock.advance(Duration::from_secs(480));
    call(&store, &clock, "srv_a", &ours);
    let told = block_on(offline.look(core::future::ready)).unwrap().told;
    assert_eq!(whats(&told), [(ours.to_string(), "srv_a is back online after 12 minutes".to_owned())]);
    assert_eq!(told[0].tell, Tell::CameBack);
    assert_eq!(block_on(offline.look(core::future::ready)).unwrap().told, [], "told once");
    let log = block_on(activity.recent(&ours, 10)).unwrap();
    assert_eq!(log.len(), 2, "went offline, then back: {log:?}");
}

#[test]
fn leaves_an_offline_servers_apps_where_they_are() {
    let (store, activity, clock) = (MemoryServers::default(), MemoryActivity::default(), ManualClock::at(0));
    let team = TeamId::first();
    call(&store, &clock, "srv_a", &team);
    let placement = shop_on("srv_a", &clock);
    assert_eq!(block_on(store.place(placement.clone())).unwrap(), Some(placement.clone()));
    clock.advance(Duration::from_secs(120));
    let offline = Offline {
        servers: &store,
        activity: &activity,
        probe: &answering(),
        clock: &clock,
        rollouts: &MemoryRollouts::default(),
    };
    assert_eq!(block_on(offline.look(core::future::ready)).unwrap().told.len(), 1);
    assert_eq!(block_on(store.placements()).unwrap(), [placement], "its app stays placed on it");
    let record = &block_on(store.list(&team)).unwrap()[0];
    assert_eq!(record.standing, weft_domain::Standing::Active, "nor does it stand any differently");
}

#[test]
fn never_tells_of_a_retired_server() {
    let (store, activity, clock) = (MemoryServers::default(), MemoryActivity::default(), ManualClock::at(0));
    assert!(block_on(store.bury(&id("srv_gone"), &TeamId::first(), clock.now())).unwrap());
    clock.advance(Duration::from_secs(3600));
    let offline = Offline {
        servers: &store,
        activity: &activity,
        probe: &answering(),
        clock: &clock,
        rollouts: &MemoryRollouts::default(),
    };
    assert_eq!(block_on(offline.look(core::future::ready)).unwrap().told, []);
}

/// A server whose router does not answer either has failed (decision 0177): its team is told what became of its
/// apps, started on the team's other servers or still placed on it, never that they keep serving.
#[test]
fn says_what_became_of_a_failed_servers_apps() {
    let (store, activity, clock) = (MemoryServers::default(), MemoryActivity::default(), ManualClock::at(0));
    let team = TeamId::first();
    call(&store, &clock, "srv_a", &team);
    call(&store, &clock, "srv_b", &team);
    assert!(block_on(store.place(shop_on("srv_a", &clock))).unwrap().is_some());
    clock.advance(Duration::from_secs(120));
    let gone = Routers(BTreeSet::new());
    let offline = Offline {
        servers: &store,
        activity: &activity,
        probe: &gone,
        clock: &clock,
        rollouts: &MemoryRollouts::default(),
    };
    let told = block_on(offline.look(core::future::ready)).unwrap().told;
    let whats: Vec<(&str, &str)> = told.iter().map(|t| (t.server.as_str(), t.entry.what.as_str())).collect();
    assert_eq!(
        whats,
        [
            (
                "srv_a",
                "srv_a went offline and its router was not reached: its apps stay on it until it is back, or until \
                 another of the team's servers takes them"
            ),
            (
                "srv_b",
                "srv_b went offline and its router was not reached: any apps it ran were started again on the \
                 team's other servers"
            ),
        ]
    );
    assert_eq!(told[0].entry.why, "its agent has not called for 2 minutes; connection refused");
}

/// The router's address, as the control plane's probe refuses one that is private and not the address
/// `WEFT_UPTIME_VIA` names: never asked.
struct Unasked;

impl UptimeProbe for Unasked {
    async fn check(&self, url: &str) -> Found {
        let host = url.trim_start_matches("http://").trim_end_matches('/');
        Found::Failed { why: format!("{host} is a private or local address"), took_ms: 0 }
    }
}

/// A router the control plane did not ask is never said to not answer: the entry says it was not reached, and why.
#[test]
fn says_why_a_failed_servers_router_was_not_reached() {
    let (store, activity, clock) = (MemoryServers::default(), MemoryActivity::default(), ManualClock::at(0));
    call(&store, &clock, "srv_a", &TeamId::first());
    clock.advance(Duration::from_secs(120));
    let offline = Offline {
        servers: &store,
        activity: &activity,
        probe: &Unasked,
        clock: &clock,
        rollouts: &MemoryRollouts::default(),
    };
    let told = block_on(offline.look(core::future::ready)).unwrap().told;
    assert_eq!(
        (told[0].entry.what.as_str(), told[0].entry.why.as_str()),
        (
            "srv_a went offline and its router was not reached: any apps it ran were started again on the team's \
             other servers",
            "its agent has not called for 2 minutes; 203.0.113.1 is a private or local address"
        )
    );
}

/// A server whose agent never said where it is reached counts as one whose router was not reached, as the failover
/// pass counts it: its apps were started elsewhere.
#[test]
fn counts_a_server_with_no_address_as_one_whose_router_does_not_answer() {
    let (store, activity, clock) = (MemoryServers::default(), MemoryActivity::default(), ManualClock::at(0));
    call(&store, &clock, "srv_nowhere", &TeamId::first());
    clock.advance(Duration::from_secs(120));
    let offline = Offline {
        servers: &store,
        activity: &activity,
        probe: &answering(),
        clock: &clock,
        rollouts: &MemoryRollouts::default(),
    };
    let told = block_on(offline.look(core::future::ready)).unwrap().told;
    assert!(told[0].entry.what.ends_with("any apps it ran were started again on the team's other servers"));
    assert_eq!(
        told[0].entry.why,
        "its agent has not called for 2 minutes; it never said where its router is reached"
    );
}

/// One team's activity log cannot be written: the server of the team after it is still told of.
#[test]
fn a_team_that_cannot_be_told_keeps_no_other_team_from_hearing() {
    let (store, activity, clock) = (MemoryServers::default(), MemoryActivity::default(), ManualClock::at(0));
    let (ours, theirs) = (TeamId::first(), TeamId::parse("team_b").unwrap());
    call(&store, &clock, "srv_a", &ours);
    call(&store, &clock, "srv_b", &theirs);
    clock.advance(Duration::from_secs(120));
    activity.refuse_for(&ours);
    let offline = Offline {
        servers: &store,
        activity: &activity,
        probe: &answering(),
        clock: &clock,
        rollouts: &MemoryRollouts::default(),
    };
    let looked = block_on(offline.look(core::future::ready)).unwrap();
    assert_eq!(looked.told.len(), 1, "{looked:?}");
    assert_eq!(looked.told[0].entry.team, theirs);
    assert!(looked.unfinished[0].starts_with("srv_a: "), "{looked:?}");
}

/// srv_a's router is given up on only once another team has been told of its own server.
struct SilentUntil<'a>(&'a AtomicBool);

impl UptimeProbe for SilentUntil<'_> {
    async fn check(&self, url: &str) -> Found {
        let mut polls = 0;
        std::future::poll_fn(|_| {
            polls += 1;
            assert!(polls < 1_000, "nobody is told until every router has been asked");
            let silent = url == "http://203.0.113.1/" && !self.0.load(Ordering::SeqCst);
            if silent { Poll::Pending } else { Poll::Ready(()) }
        })
        .await;
        Found::Failed { why: "no answer within 10 s".to_owned(), took_ms: 10_000 }
    }
}

#[test]
fn a_team_is_told_while_another_teams_router_is_still_asked() {
    let (store, activity, clock) = (MemoryServers::default(), MemoryActivity::default(), ManualClock::at(0));
    let (ours, theirs) = (TeamId::first(), TeamId::parse("team_b").unwrap());
    call(&store, &clock, "srv_a", &ours);
    call(&store, &clock, "srv_b", &theirs);
    clock.advance(Duration::from_secs(120));
    let told = AtomicBool::new(false);
    let offline = Offline {
        servers: &store,
        activity: &activity,
        probe: &SilentUntil(&told),
        clock: &clock,
        rollouts: &MemoryRollouts::default(),
    };
    let looked = block_on(offline.look(|heard| {
        assert_eq!(block_on(activity.recent(&heard.entry.team, 10)).unwrap().len(), 1, "in its log by then");
        told.fetch_or(heard.entry.team == theirs, Ordering::SeqCst);
        core::future::ready(heard)
    }));
    assert_eq!(looked.unwrap().told.len(), 2);
}

/// The store keeps the change and its word both or neither, so what could not be written is told by the next look:
/// once made first, an outage whose entry was lost was never told, every later look finding it told already.
#[test]
fn tells_at_the_next_look_what_the_store_lost_on_the_way() {
    let (store, activity, clock) = (MemoryServers::default(), MemoryActivity::default(), ManualClock::at(0));
    let team = TeamId::first();
    call(&store, &clock, "srv_a", &team);
    let offline = Offline {
        servers: &store,
        activity: &activity,
        probe: &answering(),
        clock: &clock,
        rollouts: &MemoryRollouts::default(),
    };
    let entries = || block_on(activity.recent(&team, 10)).unwrap().len();
    clock.advance(Duration::from_secs(120));
    activity.fail_next_word();
    let lost = block_on(offline.look(core::future::ready)).unwrap();
    assert_eq!((lost.told.len(), lost.unfinished.len(), entries()), (0, 1, 0), "{lost:?}");
    let told = block_on(offline.look(core::future::ready)).unwrap().told;
    assert_eq!(told.len(), 1, "it is still to be told");
    assert_eq!((told[0].tell, entries()), (Tell::WentOffline, 1));
    assert_eq!(block_on(offline.look(core::future::ready)).unwrap().told, [], "and told once");

    call(&store, &clock, "srv_a", &team);
    activity.fail_next_word();
    let lost = block_on(offline.look(core::future::ready)).unwrap();
    assert_eq!((lost.told.len(), lost.unfinished.len()), (0, 1), "{lost:?}");
    let told = block_on(offline.look(core::future::ready)).unwrap().told;
    assert_eq!(told.len(), 1, "that it is back too");
    assert_eq!((told[0].tell, entries()), (Tell::CameBack, 2));
}
