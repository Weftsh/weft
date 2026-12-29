use proptest::prelude::*;

use super::*;
use crate::env::EnvTarget;
use crate::ids::ProjectId;
use crate::server::ServerRecord;
use crate::time::Timestamp;

fn label(name: &str) -> ServerLabel {
    ServerLabel::parse(name).unwrap()
}

fn server(id: &str, labels: &[&str], online: bool, total: u64, reserved: u64) -> ServerCapacity {
    ServerCapacity {
        id: ServerId::parse(id).unwrap(),
        labels: labels.iter().map(|l| label(l)).collect(),
        online,
        memory_total_mb: total,
        memory_reserved_mb: reserved,
        takes_memory: true,
    }
}

fn need(name: &str, memory_mb: u64) -> Need {
    let mut need = Need::running_with(EnvTarget::Production, memory_mb);
    need.label = label(name);
    need
}

#[test]
fn places_on_the_labelled_server_with_the_most_room() {
    let servers = [
        server("s1", &["prod"], true, 4096, 3000),
        server("s2", &["prod"], true, 4096, 1000),
        server("s3", &["preview"], true, 8192, 0),
    ];
    assert_eq!(place(&need("prod", 512), &servers), Ok(ServerId::parse("s2").unwrap()));
}

#[test]
fn breaks_ties_by_the_lowest_id() {
    let servers = [server("s2", &["prod"], true, 1024, 0), server("s1", &["prod"], true, 1024, 0)];
    assert_eq!(place(&need("prod", 512), &servers), Ok(ServerId::parse("s1").unwrap()));
}

/// Decision 0247: what a server is doing comes before its memory, for a new app alone.
#[test]
fn a_new_app_goes_to_the_server_with_the_least_to_do_then_the_most_room() {
    let id = |id: &str| ServerId::parse(id).unwrap();
    let mut servers = vec![
        server("s_holds", &["prod"], true, 8192, 0),
        server("s_awaits", &["prod"], true, 4096, 0),
        server("s_free", &["prod"], true, 1024, 0),
        server("s_free2", &["prod"], true, 2048, 0),
        server("s_full", &["prod"], true, 256, 0),
        server("s_preview", &["preview"], true, 65_536, 0),
        server("s_away", &["prod"], false, 65_536, 0),
    ];
    let doing = |id: &ServerId| match id.as_str() {
        "s_holds" => Work::HoldsJob,
        "s_awaits" => Work::AwaitsPrebuild,
        _ => Work::Nothing,
    };
    for best in ["s_free2", "s_free", "s_awaits", "s_holds"] {
        assert_eq!(place_new(&need("prod", 512), &servers, doing), Ok(id(best)));
        servers.retain(|s| s.id != id(best));
    }
    let none = place_new(&need("prod", 512), &servers, doing);
    assert!(matches!(none, Err(NoPlacement::NotEnoughMemory { .. })), "{none:?}");
    assert_eq!(none, place(&need("prod", 512), &servers), "and says why as ever");
}

#[test]
fn says_to_connect_a_server_when_the_team_has_none() {
    let none = place(&need("prod", 256), &[]);
    assert_eq!(none, Err(NoPlacement::NoServers));
    let said = none.err().map(|why| why.to_string()).unwrap_or_default();
    assert!(said.starts_with("no server yet: connect one"), "{said}");
}

#[test]
fn explains_why_nothing_fits() {
    let none = place(&need("build", 256), &[server("s1", &["prod"], true, 1024, 0)]);
    assert_eq!(none, Err(NoPlacement::NoServerWithLabel("build".to_owned())));

    let offline = place(&need("prod", 256), &[server("s1", &["prod"], false, 1024, 0)]);
    assert_eq!(offline, Err(NoPlacement::AllOffline("prod".to_owned())));

    let full = place(&need("prod", 900), &[server("s1", &["prod"], true, 1024, 512)]);
    assert_eq!(
        full,
        Err(NoPlacement::NotEnoughMemory { label: "prod".to_owned(), need_mb: 900, most_free_mb: 512 })
    );
    assert_eq!(
        full.unwrap_err().to_string(),
        "no server labelled `prod` has 900 MB free (the most free is 512 MB)"
    );
}

/// Servers with unique ids, as a team's servers always have.
fn any_servers() -> impl Strategy<Value = Vec<ServerCapacity>> {
    let one = (
        prop::sample::subsequence(vec!["prod", "preview", "build"], 0..=3),
        any::<bool>(),
        0..8192u64,
        0..8192u64,
    );
    prop::collection::vec(one, 0..8).prop_map(|specs| {
        specs
            .into_iter()
            .enumerate()
            .map(|(i, (labels, online, total, reserved))| {
                server(&format!("s{i}"), &labels, online, total, reserved)
            })
            .collect()
    })
}

proptest! {
    #[test]
    fn a_chosen_server_always_fits_and_none_fits_better(
        servers in any_servers(),
        memory in 0..4096u64,
    ) {
        let need = need("prod", memory);
        match place(&need, &servers) {
            Ok(id) => {
                let chosen = servers.iter().find(|s| s.id == id).unwrap();
                prop_assert!(chosen.fits(&need));
                prop_assert!(servers.iter().filter(|s| s.fits(&need)).all(|s| s.free_mb() <= chosen.free_mb()));
            }
            Err(_) => prop_assert!(servers.iter().all(|s| !s.fits(&need))),
        }
    }
}

fn record(id: &str, last_seen_ms: u64, memory_mb: Option<u64>) -> ServerRecord {
    ServerRecord {
        id: ServerId::parse(id).unwrap(),
        team: crate::ids::TeamId::first(),
        agent_version: "0.1.0".to_owned(),
        first_seen: Timestamp::from_millis(0),
        last_seen: Timestamp::from_millis(last_seen_ms),
        memory_mb,
        cpus: None,
        arch: None,
        address: None,
        standing: crate::server::Standing::Active,
        labels: ServerLabel::every(),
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

fn placed(server: &str, environment: EnvTarget, memory_mb: u64) -> Placement {
    Placement {
        project: ProjectId::parse("prj_1").unwrap(),
        environment,
        server: ServerId::parse(server).unwrap(),
        memory_mb,
        placed_at: Timestamp::from_millis(0),
    }
}

#[test]
fn counts_what_placed_apps_set_aside_and_who_is_online() {
    let servers = [record("s1", 100_000, Some(4096)), record("s2", 0, Some(8192))];
    let placements = [placed("s1", EnvTarget::Production, 512), placed("s1", EnvTarget::Preview, 256)];
    let now = Timestamp::from_millis(100_000);
    let known = capacities(&servers, &placements, None, now);
    assert_eq!((known[0].memory_reserved_mb, known[0].online), (768, true));
    assert_eq!((known[1].memory_reserved_mb, known[1].online), (0, false), "quiet for 100 s");
    let need = Need::for_environment(EnvTarget::Production);
    assert_eq!(place(&need, &known), Ok(ServerId::parse("s1").unwrap()), "s2 is offline");
    let s2 = ServerId::parse("s2").unwrap();
    let asked = capacities(&servers, &placements, Some(&s2), now);
    assert_eq!(place(&need, &asked), Ok(s2), "the server asking is there, with the most room");
}

#[test]
fn counts_a_server_asking_for_the_first_time_and_one_that_cannot_tell_its_memory() {
    let s9 = ServerId::parse("s9").unwrap();
    let known = capacities(&[record("s1", 0, Some(1024))], &[], Some(&s9), Timestamp::from_millis(0));
    assert_eq!(known.len(), 2);
    let need = Need::for_environment(EnvTarget::Preview);
    assert_eq!(place(&need, &known), Ok(s9), "taken to have room for anything");
    assert!(ServerLabel::every().contains(&need.label));
}

#[test]
fn a_server_takes_figures_as_its_agent_said_and_not_before_it_is_on_record() {
    let mut says_so = record("s1", 0, Some(1024));
    says_so.takes_memory = true;
    let s9 = ServerId::parse("s9").unwrap();
    let known =
        capacities(&[says_so, record("s2", 0, Some(1024))], &[], Some(&s9), Timestamp::from_millis(0));
    let takes: Vec<_> = known.iter().map(|c| (c.id.as_str(), c.takes_memory)).collect();
    assert_eq!(takes, [("s1", true), ("s2", false), ("s9", false)]);
}

#[test]
fn places_nothing_on_a_server_that_is_draining_or_retired() {
    let mut draining = record("s1", 0, Some(65_536));
    draining.standing = crate::server::Standing::Draining;
    let mut retired = record("s2", 0, Some(65_536));
    retired.standing = crate::server::Standing::Retired;
    let small = record("s3", 0, Some(1024));
    let room =
        capacities(&[draining.clone(), retired, small], &[], Some(&draining.id), Timestamp::from_millis(0));
    let need = Need::for_environment(EnvTarget::Production);
    assert_eq!(
        place(&need, &room),
        Ok(ServerId::parse("s3").unwrap()),
        "even asking, a draining server takes none"
    );
}

#[test]
fn reads_a_teams_labels_and_places_by_them() {
    let previews_only = ServerLabel::parse_set("preview").unwrap();
    assert_eq!(ServerLabel::parse_set("prod, preview").unwrap().len(), 2);
    assert_eq!(ServerLabel::parse_set("prod staging"), Err(LabelError("staging".to_owned())));
    let none = ServerLabel::parse_set(" , ").unwrap_err().to_string();
    assert_eq!(none, "say what the server takes: prod, preview and build apps, or some of them");
    let mut big = record("s1", 0, Some(65_536));
    big.labels = previews_only;
    let small = record("s2", 0, Some(1024));
    let room = capacities(&[big, small], &[], None, Timestamp::from_millis(0));
    let production = place(&Need::for_environment(EnvTarget::Production), &room);
    assert_eq!(production, Ok(ServerId::parse("s2").unwrap()), "the big one takes previews only");
    let preview = place(&Need::for_environment(EnvTarget::Preview), &room);
    assert_eq!(preview, Ok(ServerId::parse("s1").unwrap()));
}

#[test]
fn a_new_app_goes_to_the_server_without_a_service_and_a_refusal_counts_what_services_hold() {
    let served = ServerRecord { services_mb: 512, ..record("s1", 0, Some(2048)) };
    let two = [served.clone(), record("s2", 0, Some(2048))];
    let need = |memory_mb| need("prod", memory_mb);
    let room = |servers: &[ServerRecord]| capacities(servers, &[], None, Timestamp::from_millis(0));
    assert_eq!(place_new(&need(512), &room(&two), |_| Work::Nothing), Ok(two[1].id.clone()));

    let beside = [placed("s1", EnvTarget::Production, 512)];
    let known = capacities(&[served], &beside, None, Timestamp::from_millis(0));
    assert_eq!((known[0].memory_reserved_mb, known[0].free_mb()), (1024, 1024), "the app and the service");
    let older = Need::for_environment(EnvTarget::Production);
    assert_eq!(place_new(&older, &known, |_| Work::Nothing), Ok(two[0].id.clone()), "512 fit beside them");
    let full = ServerRecord { services_mb: 1600, takes_memory: true, ..record("s1", 0, Some(2048)) };
    assert_eq!(
        place_new(&need(512), &room(&[full]), |_| Work::Nothing),
        Err(NoPlacement::NotEnoughMemory { label: "prod".to_owned(), need_mb: 512, most_free_mb: 448 })
    );
}
