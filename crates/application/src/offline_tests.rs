use std::time::Duration;

use weft_adapter_fakes::{ManualClock, MemoryActivity, MemoryServers};
use weft_domain::{AgentReport, EnvTarget, Placement, ProjectId, ServerId, TeamId};
use weft_testkit::block_on;

use super::*;

fn id(text: &str) -> ServerId {
    ServerId::parse(text).unwrap()
}

fn call(store: &MemoryServers, clock: &ManualClock, server: &str, team: &TeamId) {
    let report = AgentReport::new("0.1.0", Some(2048));
    assert!(block_on(store.seen(&id(server), team, &report, clock.now())).unwrap());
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
    let offline = Offline { servers: &store, activity: &activity, clock: &clock };
    assert_eq!(block_on(offline.look()).unwrap(), [], "both online");
    clock.advance(Duration::from_secs(150));
    call(&store, &clock, "srv_b", &theirs);
    clock.advance(Duration::from_secs(30));
    let told = block_on(offline.look()).unwrap();
    let gone =
        "srv_a went offline: its apps keep serving as they were, and deploys to it wait until it is back";
    assert_eq!(whats(&told), [(ours.to_string(), gone.to_owned())], "srv_b called 30 s ago");
    assert_eq!((told[0].server.as_str(), told[0].tell), ("srv_a", Tell::WentOffline));
    assert_eq!(told[0].entry.why, "its agent has not called for 3 minutes");
    assert_eq!((told[0].entry.by.as_str(), told[0].entry.done), (WATCHER, true));
    assert_eq!(block_on(offline.look()).unwrap(), [], "srv_a was told already");
    clock.advance(Duration::from_secs(60));
    let told = block_on(offline.look()).unwrap();
    assert_eq!(whats(&told).len(), 1, "srv_b now");
    assert_eq!(told[0].entry.team, theirs, "each team hears of its own server");
    clock.advance(Duration::from_secs(480));
    call(&store, &clock, "srv_a", &ours);
    let told = block_on(offline.look()).unwrap();
    assert_eq!(whats(&told), [(ours.to_string(), "srv_a is back online after 12 minutes".to_owned())]);
    assert_eq!(told[0].tell, Tell::CameBack);
    assert_eq!(block_on(offline.look()).unwrap(), [], "told once");
    let log = block_on(activity.recent(&ours, 10)).unwrap();
    assert_eq!(log.len(), 2, "went offline, then back: {log:?}");
}

#[test]
fn leaves_an_offline_servers_apps_where_they_are() {
    let (store, activity, clock) = (MemoryServers::default(), MemoryActivity::default(), ManualClock::at(0));
    let team = TeamId::first();
    call(&store, &clock, "srv_a", &team);
    let placement = Placement {
        project: ProjectId::parse("prj_shop").unwrap(),
        environment: EnvTarget::Production,
        server: id("srv_a"),
        memory_mb: 512,
        placed_at: clock.now(),
    };
    assert_eq!(block_on(store.place(placement.clone())).unwrap(), Some(placement.clone()));
    clock.advance(Duration::from_secs(120));
    let offline = Offline { servers: &store, activity: &activity, clock: &clock };
    assert_eq!(block_on(offline.look()).unwrap().len(), 1);
    assert_eq!(block_on(store.placements()).unwrap(), [placement], "its app stays placed on it");
    let record = &block_on(store.list(&team)).unwrap()[0];
    assert_eq!(record.standing, weft_domain::Standing::Active, "nor does it stand any differently");
}

#[test]
fn never_tells_of_a_retired_server() {
    let (store, activity, clock) = (MemoryServers::default(), MemoryActivity::default(), ManualClock::at(0));
    assert!(block_on(store.bury(&id("srv_gone"), &TeamId::first(), clock.now())).unwrap());
    clock.advance(Duration::from_secs(3600));
    let offline = Offline { servers: &store, activity: &activity, clock: &clock };
    assert_eq!(block_on(offline.look()).unwrap(), []);
}
