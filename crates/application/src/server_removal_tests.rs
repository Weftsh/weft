use weft_adapter_fakes::{
    FakeServers, ManualClock, MemoryActivity, MemoryEnv, MemoryMarketplace, MemoryProjects, MemoryServers,
    SequentialIds, TestSealer, TestSshKeys,
};
use weft_domain::marketplace::MarketplaceService;
use weft_domain::{
    AgentReport, EnvTarget, Placement, ProjectId, ServerConnection, Standing, TeamId, Timestamp,
};
use weft_ports::{Deletes, KeySeen, MarketplaceStore, ServerStore};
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
        block_on(connect.connect(&TeamId::first(), None, "203.0.113.10", Some("deploy"), None, true))
            .unwrap();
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
    remove_at(world, team, Timestamp::from_millis(20))
}

fn remove_at(world: &World, team: &TeamId, now: Timestamp) -> Result<TakenOff, RemoveError> {
    let removal = Removal { store: &world.store, sealer: &world.sealer, shell: &world.servers };
    block_on(removal.remove(team, world.connection.id.as_str(), now))
}

/// The marketplace over the same rows as `servers`.
pub(crate) fn marketplace(servers: &MemoryServers) -> MemoryMarketplace {
    let (projects, env, activity) =
        (MemoryProjects::default(), MemoryEnv::default(), MemoryActivity::default());
    MemoryMarketplace::beside(&projects, &env, &activity, servers)
}

/// The team's service `named` on `on`, whose agent calls in `now` as one that runs services.
pub(crate) fn serves(
    (servers, services): (&MemoryServers, &MemoryMarketplace),
    on: &ServerId,
    named: &str,
    now: Timestamp,
) {
    let report = AgentReport { runs_services: true, ..AgentReport::new("0.1.0", Some(2048)) };
    block_on(servers.seen(on, &TeamId::first(), &report, now)).unwrap();
    let service = weft_testkit::marketplace_room::holding(named, on.as_str(), 256);
    block_on(services.create(MarketplaceService { team: TeamId::first(), ..service })).unwrap();
}

/// Deletes the team's service `named`, which its server has yet to remove.
pub(crate) fn deletes(services: &MemoryMarketplace, named: &str) {
    let name = MarketplaceName::parse(named).unwrap();
    assert!(block_on(services.delete(&TeamId::first(), &name, Deletes::Any)).unwrap().is_some());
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
    assert_eq!(refused, RemoveError::RunsApps { server: world.connection.id.to_string(), apps: 1 });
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
    let held = KeySeen::Key(&world.connection.key.as_ref().unwrap().public_key);
    assert!(block_on(world.store.swap_key(&TeamId::first(), &world.connection.id, held, None)).unwrap());
    let taken = remove(&world).unwrap();
    assert_eq!(taken, TakenOff::Not("Weft holds no SSH key for it".to_owned()));
    assert!(ran(&world).is_empty());
    assert!(retired(&world) && !still_connected(&world));
}

fn later(than: Timestamp, by: Duration) -> Timestamp {
    Timestamp::from_millis(than.as_millis() + u64::try_from(by.as_millis()).unwrap())
}

#[test]
fn keeps_a_server_a_service_is_on_as_it_stood_and_says_how_to_take_it_elsewhere() {
    let world = world((0, "Weft is off this server"));
    let (services, on, called) =
        (marketplace(&world.store), &world.connection.id, Timestamp::from_millis(10));
    let refused = |now| {
        let refused = remove_at(&world, &TeamId::first(), now).unwrap_err();
        assert!(matches!(refused, RemoveError::HoldsServices(_)), "{refused:?}");
        let standing = block_on(world.store.list(&TeamId::first())).unwrap()[0].standing;
        assert_eq!(standing, Standing::Active, "put back as it stood");
        assert!(ran(&world).is_empty() && still_connected(&world), "kept, key and all");
        refused.to_string()
    };
    let offline = later(called, weft_domain::OFFLINE_AFTER);

    serves((&world.store, &services), on, "shop-db", called);
    let one = format!(
        "{on} runs shop-db, and a service does not move to another server: back it up (`weft marketplace backup \
         shop-db`), delete it once the backup is complete (`weft marketplace delete shop-db`), then provision it on \
         another server, restore the backup there and link it to its apps again"
    );
    assert_eq!(refused(called), one);
    assert_eq!(
        refused(offline),
        format!(
            "{on} is offline and runs shop-db: if it will not come back, delete shop-db (`weft marketplace delete \
             shop-db --without-backup`), then provision it on another server, restore its last backup there \
             and link it to its apps again"
        )
    );

    serves((&world.store, &services), on, "cache", called);
    assert_eq!(
        refused(called),
        format!(
            "{on} runs cache and shop-db, and a service does not move to another server: back each up (`weft \
             marketplace backup <service>`), delete it once its backup is complete (`weft marketplace delete \
             <service>`), then provision it on another server, restore the backup there and link it to its \
             apps again"
        )
    );
    assert_eq!(
        refused(offline),
        format!(
            "{on} is offline and runs cache and shop-db: if it will not come back, delete each (`weft marketplace \
             delete <service> --without-backup`), then provision it on another server, restore its last backup there \
             and link it to its apps again"
        )
    );
    serves((&world.store, &services), on, "queue", called);
    assert!(refused(called).starts_with(&format!("{on} runs cache, queue and shop-db, and")));

    deletes(&services, "cache");
    deletes(&services, "queue");
    let placement = Placement {
        project: ProjectId::parse("prj_shop").unwrap(),
        environment: EnvTarget::Production,
        server: on.clone(),
        memory_mb: 512,
        placed_at: Timestamp::from_millis(15),
    };
    block_on(world.store.place(placement)).unwrap();
    let apps = RemoveError::RunsApps { server: on.to_string(), apps: 1 };
    assert_eq!(refused(called), format!("{apps}. {one}"), "of its apps first");
}

#[test]
fn removes_a_server_that_is_gone_for_good_once_its_services_are_deleted() {
    let world = world((0, "never asked"));
    let (services, on) = (marketplace(&world.store), &world.connection.id);
    let called = Timestamp::from_millis(10);
    serves((&world.store, &services), on, "shop-db", called);
    block_on(world.store.pin_host_key(on, "SHA256:the-first-key")).unwrap();
    let long_after = later(called, weft_domain::OFFLINE_AFTER * 60);
    assert!(remove_at(&world, &TeamId::first(), long_after).is_err());
    deletes(&services, "shop-db");
    assert!(matches!(remove_at(&world, &TeamId::first(), long_after), Ok(TakenOff::Not(_))));
    assert!(retired(&world) && !still_connected(&world));
}
