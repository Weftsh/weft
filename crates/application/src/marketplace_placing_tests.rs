//! Which server a new service goes to, or what the person is told. The team is one of its own, `team_b`, without the srv_1
//! that `World` gives another.

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use weft_adapter_fakes::{FakeServers, TestSshKeys};
use weft_domain::marketplace::{RuntimeSpec, ServiceTemplate, TemplateStatus};
use weft_domain::{
    AppLimits, Move, MoveCause, MoveId, MovePhase, Placement, ProjectId, Spread, SpreadPhase, Standing,
};
use weft_ports::{InstallKeyStore, MoveStore, SpreadStore};

use super::*;
use crate::connect::Connect;
use crate::marketplace::ShownService;
use crate::server_install::{Install, Release, test_release};
use crate::ssh_key::{Rotated, SshKey};
use crate::ssh_key_given_up::KeysGivenUp;

#[path = "marketplace_placing_made_tests.rs"]
mod made;

fn ours() -> TeamId {
    TeamId::parse("team_b").unwrap()
}

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

/// What the catalog has none of yet: an entry that is there to be provisioned, which needs `memory_mb`.
fn needs(memory_mb: u64) -> ServiceTemplate {
    let neon = catalog_entry(&TemplateId::parse("neon").unwrap()).unwrap().clone();
    let runtime = neon.runtime.unwrap();
    let limits = AppLimits { memory_mb, ..runtime.limits };
    let runtime = Some(RuntimeSpec { image: "theirs:1", limits, ..runtime });
    ServiceTemplate { status: TemplateStatus::Available, runtime, ..neon }
}

/// `id`'s agent calls now, with `memory_mb`, and what `says` changes.
fn calls(world: &World, id: &str, memory_mb: u64, says: impl Fn(&mut AgentReport)) {
    let mut report = AgentReport { runs_services: true, ..AgentReport::new("0.4.0", Some(memory_mb)) };
    says(&mut report);
    assert!(block_on(world.servers.seen(&server(id), &ours(), &report, world.clock.now())).unwrap());
}

fn stands(world: &World, id: &str, to: Standing) {
    assert!(block_on(world.servers.stand(&server(id), Standing::Active, Standing::Draining, false)).unwrap());
    if to == Standing::Retired {
        assert!(block_on(world.servers.retire(&server(id))).unwrap());
    }
}

fn provision(
    world: &World,
    memory_mb: u64,
    name: &str,
    on: Option<&str>,
) -> Result<ShownService, MarketplaceError> {
    let name = MarketplaceName::parse(name).unwrap();
    block_on(world.marketplace().provision_entry(&ours(), &needs(memory_mb), name, on))
}

/// Where a service of 512 MB goes with no server named.
fn goes_to(world: &World, name: &str) -> String {
    provision(world, 512, name, None).unwrap().service.server.unwrap().to_string()
}

fn refused(world: &World, memory_mb: u64, on: Option<&str>) -> String {
    let why = provision(world, memory_mb, "db", on).unwrap_err().to_string();
    assert_eq!(block_on(world.services.of_team(&ours())).unwrap(), [], "a refusal writes nothing: {why}");
    why
}

/// One of each server that cannot run a service, all of them larger than those that can.
fn that_cannot(world: &World) {
    calls(world, "srv_away", 9000, |_| ());
    world.clock.advance(Duration::from_secs(60));
    calls(world, "srv_leaves", 9000, |_| ());
    stands(world, "srv_leaves", Standing::Draining);
    calls(world, "srv_gone", 9000, |_| ());
    stands(world, "srv_gone", Standing::Retired);
    made::over_ssh(world, "srv_old");
    calls(world, "srv_old", 9000, |says| says.runs_services = false);
    calls(world, "srv_plain", 9000, |says| (says.runs_services, says.plain_processes) = (false, true));
}

#[test]
fn a_service_goes_to_the_server_with_the_most_free_memory_of_those_that_can_run_it() {
    let world = World::new();
    that_cannot(&world);
    for (id, memory_mb) in [("srv_a", 1024), ("srv_b", 2048), ("srv_c", 2048)] {
        calls(&world, id, memory_mb, |_| ());
    }
    let went: Vec<_> = ["one", "two", "three", "four"].map(|name| goes_to(&world, name)).into();
    assert_eq!(went, ["srv_b", "srv_c", "srv_b", "srv_c"], "each counts what the others hold");
    let named = provision(&world, 512, "five", Some(" srv_a ")).unwrap();
    assert_eq!(named.service.server, Some(server("srv_a")), "the one that was named, however full");
}

/// Takes 512 MB on srv_b, as something the project has or beside it.
type Hold = fn(&World, ProjectId, Timestamp);

#[test]
fn free_memory_is_what_apps_moves_spreads_and_services_leave() {
    let at = Timestamp::from_millis(1);
    let holds: [(&str, Hold); 4] = [
        ("an app", |_, _, _| ()),
        ("a booked move", |world, project, at| {
            let (from, to) = (server("srv_a"), server("srv_b"));
            let booking = Move {
                id: MoveId::parse("mov_1").unwrap(),
                team: ours(),
                project,
                environment: EnvTarget::Production,
                from,
                to,
                memory_mb: 512,
                phase: MovePhase::Booked,
                cause: MoveCause::Drain,
                booked_at: at,
                changed_at: at,
                names_at: None,
                led_at: None,
                why: None,
            };
            assert!(block_on(world.servers.book(booking)).unwrap());
        }),
        ("a spread", |world, project, at| {
            let (team, on, phase) = (ours(), server("srv_b"), SpreadPhase::Starting);
            let spread =
                Spread { team, project, server: on, memory_mb: 512, phase, made_at: at, left_at: None };
            assert!(block_on(world.servers.spread(spread, Timestamp::from_millis(0))).unwrap());
        }),
        ("a service", |world, _, _| {
            provision(world, 512, "cache", Some("srv_b")).unwrap();
        }),
    ];
    for (what, hold) in holds {
        let world = World::new();
        let new = NewProject {
            name: "shop".into(),
            repo: "acme/shop".into(),
            root_directory: None,
            production_branch: None,
            dockerfile_path: None,
            node_version: None,
        };
        let shop = block_on(world.projects_api().create(&ours(), &new)).unwrap().id;
        calls(&world, "srv_a", 1024, |_| ());
        let (project, environment) = (shop.clone(), EnvTarget::Production);
        let app = Placement { project, environment, server: server("srv_a"), memory_mb: 512, placed_at: at };
        assert!(block_on(world.servers.place(app)).unwrap().is_some());
        calls(&world, "srv_b", 1024, |_| ());
        hold(&world, shop, at);
        let full = if what == "an app" { "srv_a" } else { "srv_b" };
        let why = provision(&world, 1024, "db", Some(full)).unwrap_err().to_string();
        assert!(why.starts_with(&format!("{full} has 512 MB free of the 1024 MB")), "{what}: {why}");
        // The last of these holds a service and no app.
        assert!(
            why.contains("or delete a service on it (`weft marketplace delete <name>`)"),
            "{what}: {why}"
        );
        calls(&world, "srv_c", 768, |_| ());
        let other = if what == "an app" { "srv_b" } else { "srv_c" };
        assert_eq!(goes_to(&world, "db"), other, "{what}");
    }
}

#[test]
fn a_server_that_cannot_run_it_is_refused_by_name_with_what_to_do() {
    let world = World::new();
    that_cannot(&world);
    calls(&world, "srv_small", 500, |_| ());
    let other = "name another server, or none for the one with the most room";
    let log = "`journalctl -u weft-agent` there says why";
    for (on, why) in [
        ("srv_away", "is offline: `systemctl status weft-agent` there says why its agent does not call. Or ".into()),
        ("srv_leaves", "is draining: `weft servers undrain srv_leaves` takes it back. Or ".into()),
        ("srv_gone", "was removed: ".to_owned()),
        (
            "srv_old",
            format!(
                "says it runs no services, as an agent of an older release does (its agent is 0.4.0): `weft servers \
                 rotate-key srv_old` makes an SSH key to add there if Weft holds none, then `weft servers install \
                 srv_old` puts the newest agent there, and if it still runs no services, {log}. Or "
            ),
        ),
        (
            "srv_plain",
            format!(
                "runs apps as plain processes, and a service runs only in a container: {log} its agent runs no \
                 containers. Or "
            ),
        ),
        (
            "srv_small",
            "has 500 MB free of the 512 MB the service needs: remove an app from it or give one less memory, or \
             delete a service on it (`weft marketplace delete <name>`). Or "
                .into(),
        ),
    ] {
        assert_eq!(refused(&world, 512, Some(on)), format!("{on} {why}{other}"));
    }
}

/// Does what the refusal of a server with an old agent says, command by command as it names them, where Weft has given up
/// its SSH key (decision 0251) and where the team kept it.
#[test]
fn what_the_refusal_of_an_old_agent_says_to_run_works_in_its_order() {
    const HOST: &str = "203.0.113.10";
    const FACTS: &[u8] =
        b"x86_64\n--- os-release\nPRETTY_NAME=\"Ubuntu 24.04.1 LTS\"\nVERSION_ID=\"24.04\"\nID=ubuntu\n\
        --- weft\nsystemd=yes\nroot=root\n";
    for kept in [false, true] {
        let world = World::new();
        world.ids.next("srv"); // srv_1 is the other team's.
        let World { servers: store, sealer, clock, activity, .. } = &world;
        let (keys, shell) = (TestSshKeys::default(), FakeServers::default());
        let connect = Connect { store, keys: &keys, sealer, ids: &world.ids, clock };
        let connected = block_on(connect.connect(&ours(), None, HOST, Some("deploy"), None, kept)).unwrap();
        let id = connected.id.as_str();
        shell.add(HOST, |_command, _stdin| (0, FACTS.to_vec(), Vec::new()));
        shell.authorize(HOST, "deploy", &connected.key.unwrap().public_key);
        calls(&world, id, 1024, |says| says.runs_services = false);
        block_on(store.admit(&connected.id, &ours(), 7, "ed25519:07", None)).unwrap();
        block_on(store.own_key_used(&connected.id, &ours(), Some("ed25519:07"), None)).unwrap();
        let turn = KeysGivenUp { installs: store, sealer, shell: &shell, activity, clock };
        assert_eq!(block_on(turn.give_up(&connected.id)).unwrap(), !kept);

        let why = refused(&world, 512, Some(id));
        let commands =
            why.split('`').skip(1).step_by(2).filter_map(|said| said.strip_prefix("weft servers "));
        let mut ran = Vec::new();
        for (command, on) in commands.filter_map(|command| command.split_once(' ')) {
            ran.push(command);
            if command == "rotate-key" {
                let key = SshKey { store, keys: &keys, sealer, shell: &shell, stamp: || 8 };
                match block_on(key.rotate(&ours(), on)).unwrap() {
                    Rotated::ToAdd { public_key } if !kept => shell.authorize(HOST, "deploy", &public_key),
                    did => assert!(kept && matches!(did, Rotated::Done { .. }), "{did:?}"),
                }
            } else {
                let install = Install { store, installs: store, sealer, shell: &shell, clock };
                let release = Release { team: &ours(), stamp: 9, ..test_release() };
                let did = block_on(install.install(on, &release, None, false));
                assert!(did.is_ok(), "`weft servers {command} {on}`, kept {kept}: {}", did.unwrap_err());
            }
        }
        assert_eq!(ran, ["rotate-key", "install"], "{why}");
        calls(&world, id, 1024, |_| ());
        assert_eq!(goes_to(&world, "db"), id, "the newest agent runs services");
    }
}

#[test]
fn another_teams_server_is_answered_as_one_there_is_not() {
    let world = World::new();
    calls(&world, "srv_a", 1024, |_| ());
    let other = TeamId::parse("team_other").unwrap();
    let report = AgentReport { runs_services: true, ..AgentReport::new("0.4.0", Some(9000)) };
    assert!(block_on(world.servers.seen(&server("srv_theirs"), &other, &report, world.clock.now())).unwrap());
    for id in ["srv_theirs", "srv_none"] {
        let why = format!("the team has no server {id}: `weft servers list` shows those it has");
        assert_eq!(refused(&world, 512, Some(id)), why);
    }
    let why = refused(&world, 4096, None);
    assert!(why.contains("srv_a has 1024 MB free") && !why.contains("srv_theirs"), "{why}");
}

#[test]
fn with_none_named_the_refusal_says_what_stops_each_server() {
    let world = World::new();
    let none = "the team has no server yet: connect one with `weft servers connect <host>`, then provision this again";
    assert_eq!(refused(&world, 512, None), none);
    calls(&world, "srv_gone", 9000, |_| ());
    stands(&world, "srv_gone", Standing::Retired);
    assert_eq!(refused(&world, 512, None), none, "one that was removed is none");
    calls(&world, "srv_b", 400, |_| ());
    calls(&world, "srv_a", 500, |_| ());
    calls(&world, "srv_c", 4096, |_| ());
    stands(&world, "srv_c", Standing::Draining);
    assert_eq!(
        refused(&world, 512, Some("  ")),
        "no server of the team's can take it. srv_c is draining: `weft servers undrain srv_c` takes it back; srv_b has \
         400 MB free of the 512 MB the service needs, srv_a has 500 MB free of the 512 MB the service needs: remove an \
         app from it or give one less memory, or delete a service on it (`weft marketplace delete <name>`). Or connect \
         another with `weft servers connect <host>`"
    );
}

/// A clock at which `then` happens the second time it is read: after the servers were read, before the service is written.
struct Meanwhile<F> {
    reads: AtomicU32,
    then: F,
}

impl<F: Fn() + Send + Sync> Clock for Meanwhile<F> {
    fn now(&self) -> Timestamp {
        if self.reads.fetch_add(1, Ordering::Relaxed) == 1 {
            (self.then)();
        }
        Timestamp::from_millis(1_000)
    }
}

#[test]
fn a_server_drained_since_it_was_looked_at_is_looked_at_again() {
    for named in [None, Some("srv_b")] {
        let world = World::new();
        calls(&world, "srv_a", 1024, |_| ());
        calls(&world, "srv_b", 2048, |_| ());
        let drains = || stands(&world, "srv_b", Standing::Draining);
        let clock = Meanwhile { reads: AtomicU32::new(0), then: drains };
        let market = Marketplace { clock: &clock as &dyn Clock, ..world.marketplace() };
        let name = MarketplaceName::parse("db").unwrap();
        let did = block_on(market.provision_entry(&ours(), &needs(512), name, named));
        match named {
            None => assert_eq!(did.unwrap().service.server, Some(server("srv_a"))),
            Some(_) => assert!(did.unwrap_err().to_string().starts_with("srv_b is draining: ")),
        }
    }
}

/// A later release's catalog may name another image, or more memory.
#[test]
fn a_service_keeps_the_image_and_the_memory_its_template_had() {
    let world = World::new();
    calls(&world, "srv_a", 1024, |_| ());
    let shown = provision(&world, 700, "db", None).unwrap();
    let kept = block_on(world.services.find_id(&ours(), &shown.service.id)).unwrap().unwrap();
    assert_eq!((kept.image.as_deref(), kept.memory_mb), (Some("theirs:1"), Some(700)));
}

#[test]
fn a_service_says_since_when_nothing_is_known_of_it_while_its_server_is_offline() {
    let world = World::new();
    calls(&world, "srv_a", 1024, |_| ());
    assert_eq!(provision(&world, 512, "db", None).unwrap().server_silent_since, None);
    let called = world.clock.now();
    let show = || block_on(world.marketplace().show(&ours(), "db")).unwrap();
    world.clock.advance(Duration::from_secs(60));
    let shown = show();
    assert_eq!(shown.server_silent_since, Some(called));
    assert_eq!(shown.service.status, ServiceStatus::Provisioning, "as it last was");
    calls(&world, "srv_a", 1024, |_| ());
    assert_eq!(show().server_silent_since, None);
}
