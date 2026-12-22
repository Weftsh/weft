use weft_adapter_fakes::{FakeServers, ManualClock, MemoryServers, SequentialIds, TestSealer, TestSshKeys};
use weft_domain::{
    AgentReport, EnvTarget, Move, MoveCause, MoveId, MovePhase, Placement, ProjectId, ServerConnection,
    Spread, SpreadEvent, SpreadPhase, Standing, TeamId, Timestamp,
};
use weft_ports::{MoveStore, ServerStore, SpreadStore};
use weft_testkit::block_on;

use super::*;
use crate::connect::Connect;

struct World {
    store: MemoryServers,
    sealer: TestSealer,
    servers: FakeServers,
    connection: ServerConnection,
}

/// A server connected as `deploy@203.0.113.10`, which has Weft's key and answers `weft-uninstall` with `answer`.
fn world(answer: (u32, &'static str)) -> World {
    let (store, keys, sealer) = (MemoryServers::default(), TestSshKeys::default(), TestSealer::default());
    let (ids, clock) = (SequentialIds::default(), ManualClock::at(5));
    let connect = Connect { store: &store, keys: &keys, sealer: &sealer, ids: &ids, clock: &clock };
    let connection =
        block_on(connect.connect(&TeamId::first(), None, "203.0.113.10", Some("deploy"), None)).unwrap();
    let servers = FakeServers::default();
    servers.add("203.0.113.10", move |_command, _stdin| (answer.0, answer.1.as_bytes().to_vec(), Vec::new()));
    servers.authorize("203.0.113.10", "deploy", &connection.key.as_ref().unwrap().public_key);
    World { store, sealer, servers, connection }
}

/// Its agent calls in, as an installed server's does.
fn called_in(world: &World) {
    let report = AgentReport::new("0.1.0", Some(2048));
    block_on(world.store.seen(&world.connection.id, &TeamId::first(), &report, Timestamp::from_millis(10)))
        .unwrap();
}

fn remove_as(world: &World, team: &TeamId) -> Result<TakenOff, RemoveError> {
    let removal = Removal { store: &world.store, sealer: &world.sealer, shell: &world.servers };
    block_on(removal.remove(team, world.connection.id.as_str(), Timestamp::from_millis(20)))
}

fn remove(world: &World) -> Result<TakenOff, RemoveError> {
    remove_as(world, &TeamId::first())
}

fn ran(world: &World) -> Vec<String> {
    world.servers.ran().into_iter().map(|r| r.command).collect()
}

fn retired(world: &World) -> bool {
    block_on(world.store.retired(&world.connection.id)).unwrap()
}

fn standing(world: &World) -> Standing {
    let records = block_on(world.store.list(&TeamId::first())).unwrap();
    records.iter().find(|r| r.id == world.connection.id).unwrap().standing
}

/// shop's production at home on srv_home, another of the team's servers, with 512 MB.
fn shop_at_home(world: &World) -> Placement {
    let home = ServerId::parse("srv_home").unwrap();
    let report = AgentReport::new("0.1.0", Some(2048));
    block_on(world.store.seen(&home, &TeamId::first(), &report, Timestamp::from_millis(10))).unwrap();
    let placement = Placement {
        project: ProjectId::parse("shop").unwrap(),
        environment: EnvTarget::Production,
        server: home,
        memory_mb: 512,
        placed_at: Timestamp::from_millis(15),
    };
    block_on(world.store.place(placement)).unwrap().unwrap()
}

/// shop's production spread from its home to the server, then taken on by each of `events`.
fn spread_here(world: &World, events: &[SpreadEvent]) {
    let shop = shop_at_home(world);
    let spread = Spread {
        team: TeamId::first(),
        project: shop.project.clone(),
        server: world.connection.id.clone(),
        memory_mb: shop.memory_mb,
        phase: SpreadPhase::Starting,
        made_at: Timestamp::from_millis(16),
        left_at: None,
    };
    assert!(block_on(world.store.spread(spread, Timestamp::from_millis(0))).unwrap());
    for event in events {
        assert!(block_on(world.store.advance_spread(&shop.project, &world.connection.id, *event)).unwrap());
    }
}

fn still_connected(world: &World) -> bool {
    block_on(world.store.connection(&TeamId::first(), &world.connection.id)).unwrap().is_some()
}

#[test]
fn takes_weft_off_an_empty_server_retires_it_and_forgets_its_key() {
    let world = world((0, "Weft is off this server"));
    called_in(&world);
    assert_eq!(remove(&world), Ok(TakenOff::Done));
    assert_eq!(ran(&world), [UNINSTALL_COMMAND, weft_ports::KEY_EDIT_COMMAND]);
    assert_eq!(
        world.servers.authorized("203.0.113.10", "deploy"),
        Vec::<String>::new(),
        "its own line taken out"
    );
    assert!(retired(&world), "its key reaches nothing now");
    assert!(!still_connected(&world), "Weft holds no way into it");
}

#[test]
fn names_its_line_to_remove_by_hand_when_it_took_itself_off_but_not_its_key() {
    let world = world((0, "never asked"));
    called_in(&world);
    let public = world.connection.key.as_ref().unwrap().public_key.clone();
    // The uninstall works, and then the server lets the key in no more: someone took it out meanwhile.
    let (servers, line) = (world.servers.clone(), public.clone());
    world.servers.add("203.0.113.10", move |_command, _stdin| {
        servers.unauthorize("203.0.113.10", "deploy", &line);
        (0, b"Weft is off this server".to_vec(), Vec::new())
    });
    world.servers.authorize("203.0.113.10", "deploy", &public);
    let Ok(TakenOff::KeyLeft { line, why }) = remove(&world) else {
        panic!("its key said to be off the server")
    };
    assert_eq!(line, public);
    assert!(why.contains("did not accept Weft's key"), "{why}");
    assert!(retired(&world) && !still_connected(&world), "removed, and the key forgotten, all the same");
}

#[test]
fn keeps_a_server_an_app_is_placed_on_as_it_stood_and_runs_nothing_there() {
    let world = world((0, "Weft is off this server"));
    called_in(&world);
    let placement = Placement {
        project: ProjectId::parse("prj_shop").unwrap(),
        environment: EnvTarget::Production,
        server: world.connection.id.clone(),
        memory_mb: 512,
        placed_at: Timestamp::from_millis(15),
    };
    block_on(world.store.place(placement)).unwrap();
    let refused = remove(&world).unwrap_err();
    let still = StillRuns { server: world.connection.id.clone(), apps: 1, draining: false };
    assert_eq!(refused, RemoveError::RunsApps(still));
    assert!(refused.to_string().contains("runs 1 app(s)"), "{refused}");
    let standing = block_on(world.store.list(&TeamId::first())).unwrap()[0].standing;
    assert_eq!(standing, Standing::Active, "put back as it stood");
    assert!(ran(&world).is_empty());
    assert!(still_connected(&world), "kept, key and all");
}

#[test]
fn removes_a_server_it_cannot_reach_all_the_same_and_says_why() {
    let world = world((0, "never asked"));
    called_in(&world);
    // It presents another key than the one it first presented: a box that is not the server any more.
    block_on(world.store.pin_host_key(&world.connection.id, "SHA256:the-first-key")).unwrap();
    let Ok(TakenOff::Not(why)) = remove(&world) else { panic!("removed, though not taken off") };
    assert!(why.contains("host key"), "{why}");
    assert!(ran(&world).is_empty(), "nothing is sent to a server that presents another key");
    assert!(retired(&world));
    assert!(!still_connected(&world));
}

#[test]
fn says_what_weft_uninstall_said_when_it_stopped() {
    let world = world((1, "sudo: a password is required\n"));
    called_in(&world);
    let Ok(TakenOff::Not(why)) = remove(&world) else { panic!("removed, though not taken off") };
    assert!(why.contains("exit status 1") && why.contains("sudo: a password is required"), "{why}");
    assert!(retired(&world));
}

#[test]
fn buries_a_server_whose_agent_never_called_in_and_runs_nothing_there() {
    let world = world((0, "never asked"));
    assert_eq!(remove(&world), Ok(TakenOff::NeverInstalled));
    assert!(ran(&world).is_empty());
    assert!(retired(&world), "an agent calling in later finds it retired");
    assert!(!still_connected(&world));
}

#[test]
fn another_teams_server_or_one_nobody_has_is_not_found() {
    let world = world((0, "never asked"));
    called_in(&world);
    let other = TeamId::parse("team_other").unwrap();
    assert_eq!(remove_as(&world, &other), Err(RemoveError::NotFound(world.connection.id.to_string())));
    let removal = Removal { store: &world.store, sealer: &world.sealer, shell: &world.servers };
    let unknown = block_on(removal.remove(&TeamId::first(), "srv_nobody", Timestamp::from_millis(20)));
    assert_eq!(unknown, Err(RemoveError::NotFound("srv_nobody".to_owned())));
    assert!(!retired(&world) && still_connected(&world) && ran(&world).is_empty());
}

#[test]
fn a_server_removed_already_is_said_to_be() {
    let world = world((0, "Weft is off this server"));
    called_in(&world);
    remove(&world).unwrap();
    let again = remove(&world);
    assert_eq!(again, Err(RemoveError::AlreadyRemoved(world.connection.id.to_string())));
    assert_eq!(
        ran(&world).iter().filter(|command| *command == UNINSTALL_COMMAND).count(),
        1,
        "taken off once"
    );
}

#[test]
fn removes_a_server_whose_key_was_revoked_and_says_weft_could_not_take_itself_off() {
    let world = world((0, "Weft is off this server"));
    called_in(&world);
    let public = world.connection.key.as_ref().map(|key| key.public_key.as_str());
    assert!(block_on(world.store.swap_key(&TeamId::first(), &world.connection.id, public, None)).unwrap());
    let taken = remove(&world).unwrap();
    assert_eq!(taken, TakenOff::Not("Weft holds no SSH key for it since it was revoked".to_owned()));
    assert!(ran(&world).is_empty());
    assert!(retired(&world) && !still_connected(&world));
}

#[test]
fn a_server_that_serves_a_production_beside_its_home_goes_on_serving_it_until_it_is_drained() {
    let world = world((0, "Weft is off this server"));
    called_in(&world);
    spread_here(&world, &[SpreadEvent::Serve]);
    let serving = block_on(world.store.spreads()).unwrap();
    let id = world.connection.id.clone();
    let refused = remove(&world).unwrap_err().to_string();
    assert_eq!(block_on(world.store.spreads()).unwrap(), serving, "a removal refused ends nothing");
    assert_eq!(standing(&world), Standing::Active);
    assert_eq!(
        refused,
        format!(
            "{id} still runs 1 app(s): drain it first with `weft servers drain {id}`, which moves them to the team's \
             other servers"
        )
    );

    assert!(block_on(world.store.stand(&id, Standing::Active, Standing::Draining, false)).unwrap());
    let refused = remove(&world).unwrap_err().to_string();
    assert_eq!(refused, format!("{id} still runs 1 app(s), which are leaving it: try again once they have"));
    assert_eq!(standing(&world), Standing::Draining, "its drain goes on");
    assert!(ran(&world).is_empty() && still_connected(&world));

    let shop = ProjectId::parse("shop").unwrap();
    assert!(block_on(world.store.names_left(&shop, &id, Timestamp::from_millis(30))).unwrap());
    assert!(block_on(world.store.advance_spread(&shop, &id, SpreadEvent::Gone)).unwrap());
    assert_eq!(remove(&world), Ok(TakenOff::Done));
}

#[test]
fn a_production_that_only_starts_on_a_server_does_not_keep_it() {
    let world = world((0, "Weft is off this server"));
    called_in(&world);
    spread_here(&world, &[]);
    assert_eq!(remove(&world), Ok(TakenOff::Done));
    assert!(block_on(world.store.spreads()).unwrap().is_empty(), "ended with the server, before it served");
}

#[test]
fn an_app_on_its_way_to_a_server_keeps_it_and_goes_on_its_way() {
    let world = world((0, "Weft is off this server"));
    called_in(&world);
    let shop = shop_at_home(&world);
    let at = Timestamp::from_millis(17);
    let booking = Move {
        id: MoveId::parse("mov_1").unwrap(),
        team: TeamId::first(),
        project: shop.project,
        environment: shop.environment,
        from: shop.server,
        to: world.connection.id.clone(),
        memory_mb: shop.memory_mb,
        phase: MovePhase::Booked,
        cause: MoveCause::Drain,
        booked_at: at,
        changed_at: at,
        names_at: None,
        why: None,
    };
    assert!(block_on(world.store.book(booking.clone())).unwrap());
    let refused = remove(&world).unwrap_err().to_string();
    assert!(refused.contains("still runs 1 app(s)"), "{refused}");
    assert_eq!(standing(&world), Standing::Active);
    assert_eq!(block_on(world.store.moving()).unwrap(), [booking]);
}
