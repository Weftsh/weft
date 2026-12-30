//! The `MarketplaceStore` contract for the memory a service holds on its server, which nothing else is given there
//! (`RoomKept` in `specs/tla/Placement.tla` and `specs/tla/Moves.tla`, `must-fail-uncounted`):
//! `weft_testkit::marketplace_room_contract!(((services, servers), guard))`, the two over one database.

use weft_domain::marketplace::MarketplaceService;
use weft_domain::{
    AgentReport, EnvTarget, Move, MoveCause, MoveEvent, MoveId, MovePhase, Placement, ProjectId, Spread,
    SpreadEvent, SpreadPhase, Standing, TeamId, Timestamp,
};
use weft_ports::{Deletes, MarketplaceStore, MarketplaceStoreError, MoveStore, ServerStore, SpreadStore};

use crate::marketplace_store::{name, service, team};
use crate::server_store::{ours, server};

const fn at(ms: u64) -> Timestamp {
    Timestamp::from_millis(ms)
}

/// `team`'s server `id` calls, with `memory_mb`, and says whether it runs services.
pub(crate) async fn calls(
    servers: &impl ServerStore,
    id: &str,
    team: &TeamId,
    memory_mb: Option<u64>,
    runs: bool,
) {
    let report = AgentReport { runs_services: runs, ..AgentReport::new("0.1.0", memory_mb) };
    assert!(servers.seen(&server(id), team, &report, at(100)).await.unwrap());
}

/// `ours`'s service `named`, which holds `memory_mb` on `on`.
pub fn holding(named: &str, on: &str, memory_mb: u64) -> MarketplaceService {
    MarketplaceService {
        team: ours(),
        server: Some(server(on)),
        image: Some("postgres:17@sha256:0f".to_owned()),
        memory_mb: Some(memory_mb),
        ..service("team_a", named, &format!("svc_{named}"))
    }
}

/// Whether a new app of `memory_mb` may be placed on `on`.
async fn takes(servers: &impl ServerStore, app: &str, on: &str, memory_mb: u64) -> bool {
    let (project, environment) = (ProjectId::parse(app).unwrap(), EnvTarget::Production);
    let new = Placement { project, environment, server: server(on), memory_mb, placed_at: at(9) };
    servers.place(new).await.unwrap().is_some()
}

pub async fn a_service_is_written_with_its_server_image_and_memory(
    (services, servers): &(impl MarketplaceStore, impl ServerStore),
) {
    calls(servers, "srv_1", &ours(), Some(1024), true).await;
    let db = holding("db", "srv_1", 512);
    services.create(db.clone()).await.unwrap();
    assert_eq!(services.find(&ours(), &db.name).await.unwrap(), Some(db.clone()));
    assert_eq!(services.of_team(&ours()).await.unwrap(), [db]);
}

/// Each refusal, the first that holds, and nothing written. Another team's server is answered as one there is not.
pub async fn a_service_is_written_only_where_its_server_takes_it(
    (services, servers): &(impl MarketplaceStore, impl ServerStore),
) {
    calls(servers, "srv_theirs", &team("team_b"), Some(4096), true).await;
    calls(servers, "srv_older", &ours(), Some(4096), false).await;
    calls(servers, "srv_leaves", &ours(), Some(4096), true).await;
    calls(servers, "srv_1", &ours(), Some(600), true).await;
    let leaves = server("srv_leaves");
    assert!(servers.stand(&leaves, Standing::Active, Standing::Draining, false).await.unwrap());
    for (on, memory_mb, why) in [
        ("srv_none", 1, MarketplaceStoreError::NoServer),
        ("srv_theirs", 1, MarketplaceStoreError::NoServer),
        ("srv_leaves", 1, MarketplaceStoreError::ServerStands(Standing::Draining)),
        ("srv_older", 1, MarketplaceStoreError::RunsNoServices),
        ("srv_1", 601, MarketplaceStoreError::NoRoom),
    ] {
        assert_eq!(services.create(holding("db", on, memory_mb)).await, Err(why), "{on}");
        assert_eq!(services.of_team(&ours()).await.unwrap(), [], "{on}: nothing is written");
    }
    services.create(holding("db", "srv_1", 600)).await.unwrap();
}

pub async fn a_service_holds_its_memory_beside_apps_and_other_services(
    (services, servers): &(impl MarketplaceStore, impl ServerStore),
) {
    calls(servers, "srv_1", &ours(), Some(1024), true).await;
    assert!(takes(servers, "shop", "srv_1", 256).await);
    services.create(holding("db", "srv_1", 512)).await.unwrap();
    assert_eq!(
        services.create(holding("cache", "srv_1", 257)).await,
        Err(MarketplaceStoreError::NoRoom),
        "shop and db leave 256"
    );
    assert!(!takes(servers, "blog", "srv_1", 257).await, "for an app too");
    assert!(takes(servers, "blog", "srv_1", 256).await, "which fills it exactly");
    assert_eq!(services.create(holding("cache", "srv_1", 1)).await, Err(MarketplaceStoreError::NoRoom));
}

/// A row from before has no memory written down, and one without a server is nowhere yet.
pub async fn a_service_without_a_server_or_a_memory_holds_nothing(
    (services, servers): &(impl MarketplaceStore, impl ServerStore),
) {
    calls(servers, "srv_1", &ours(), Some(512), true).await;
    let nowhere = MarketplaceService { server: None, ..holding("nowhere", "srv_1", 4096) };
    services.create(nowhere).await.unwrap();
    assert!(takes(servers, "shop", "srv_1", 512).await);
    let before = MarketplaceService { memory_mb: None, image: None, ..holding("before", "srv_1", 0) };
    services.create(before.clone()).await.unwrap();
    assert_eq!(services.find(&ours(), &before.name).await.unwrap(), Some(before));
}

pub async fn a_service_of_any_size_goes_where_the_server_has_not_said_its_memory(
    (services, servers): &(impl MarketplaceStore, impl ServerStore),
) {
    calls(servers, "srv_1", &ours(), None, true).await;
    services.create(holding("db", "srv_1", 1 << 40)).await.unwrap();
}

/// The move of `shop` from srv_home to srv_1.
fn moves() -> Move {
    Move {
        id: MoveId::parse("mov_1").unwrap(),
        team: ours(),
        project: ProjectId::parse("shop").unwrap(),
        environment: EnvTarget::Production,
        from: server("srv_home"),
        to: server("srv_1"),
        memory_mb: 512,
        phase: MovePhase::Booked,
        cause: MoveCause::Drain,
        booked_at: at(5),
        changed_at: at(5),
        names_at: None,
        led_at: None,
        why: None,
    }
}

/// `shop`'s spread to srv_1.
fn spreads() -> Spread {
    Spread {
        team: ours(),
        project: ProjectId::parse("shop").unwrap(),
        server: server("srv_1"),
        memory_mb: 512,
        phase: SpreadPhase::Starting,
        made_at: at(5),
        left_at: None,
    }
}

/// Whether srv_1 has 512 MB for each that wants them: a placement, which stays, and then a move, a spread and a failover of
/// `shop`, which is `placed` on srv_home. The move and the spread end again.
async fn goes_to(servers: &(impl ServerStore + MoveStore + SpreadStore), placed: &Placement) -> [bool; 4] {
    let placement = takes(servers, "blog", "srv_1", 512).await;
    let booked = servers.book(moves()).await.unwrap();
    if booked {
        assert!(servers.advance(&moves().id, MoveEvent::Cancel, at(6), None).await.unwrap());
    }
    let spread = servers.spread(spreads(), at(0)).await.unwrap();
    if spread {
        assert!(servers.advance_spread(&placed.project, &server("srv_1"), SpreadEvent::End).await.unwrap());
    }
    // srv_home last called before the cutoff, so it has failed for whoever asks with this one.
    let failed_over = servers.fail_over(placed, &server("srv_1"), 512, at(50), at(101), "it failed").await;
    [placement, booked, spread, failed_over.unwrap()]
}

/// Whoever judges the server's room finds the service's memory taken, and free again once the team deletes it.
pub async fn a_services_memory_goes_to_no_placement_move_spread_or_failover_until_it_is_deleted(
    (services, servers): &(impl MarketplaceStore, impl ServerStore + MoveStore + SpreadStore),
) {
    calls(servers, "srv_1", &ours(), Some(1024), true).await;
    let report = AgentReport::new("0.1.0", None);
    assert!(servers.seen(&server("srv_home"), &ours(), &report, at(10)).await.unwrap());
    assert!(takes(servers, "shop", "srv_home", 512).await);
    let shop = servers.placements_of(&[spreads().project]).await.unwrap().remove(0);
    services.create(holding("db", "srv_1", 1024)).await.unwrap();
    assert_eq!(goes_to(servers, &shop).await, [false; 4]);
    assert!(services.delete(&ours(), &name("db"), Deletes::Any).await.unwrap().is_some());
    assert_eq!(goes_to(servers, &shop).await, [true; 4]);
}

/// Every read of a server's record says what its services hold, for whoever looks for room; its agent's next call leaves
/// that as it is.
pub async fn a_server_is_read_with_what_its_services_hold(
    (services, servers): &(impl MarketplaceStore, impl ServerStore),
) {
    calls(servers, "srv_1", &ours(), Some(2048), true).await;
    calls(servers, "srv_2", &ours(), Some(2048), true).await;
    let held = async || {
        let team = ours();
        let listed = servers.list(&team).await.unwrap();
        assert_eq!(servers.list_of(std::slice::from_ref(&team)).await.unwrap(), listed);
        assert_eq!(servers.fleet(at(0)).await.unwrap(), listed);
        listed.iter().map(|s| s.services_mb).collect::<Vec<_>>()
    };
    assert_eq!(held().await, [0, 0]);
    services.create(holding("db", "srv_1", 512)).await.unwrap();
    services.create(holding("cache", "srv_1", 256)).await.unwrap();
    let before = MarketplaceService { memory_mb: None, ..holding("before", "srv_2", 0) };
    services.create(before).await.unwrap();
    assert!(takes(servers, "shop", "srv_1", 128).await);
    assert_eq!(held().await, [768, 0], "of its services alone, and none of one with no memory written down");
    calls(servers, "srv_1", &ours(), Some(2048), true).await;
    assert_eq!(held().await, [768, 0]);
    services.delete(&ours(), &name("db"), Deletes::Any).await.unwrap();
    assert_eq!(held().await, [256, 0]);
}

#[macro_export]
macro_rules! marketplace_room_contract {
    (async $make:expr, $run:path) => {
        mod marketplace_room_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(marketplace_room; async $make, $run;
                a_service_is_written_with_its_server_image_and_memory,
                a_service_is_written_only_where_its_server_takes_it,
                a_service_holds_its_memory_beside_apps_and_other_services,
                a_service_without_a_server_or_a_memory_holds_nothing,
                a_service_of_any_size_goes_where_the_server_has_not_said_its_memory,
                a_services_memory_goes_to_no_placement_move_spread_or_failover_until_it_is_deleted,
                a_server_is_read_with_what_its_services_hold);
        }
    };
    ($make:expr) => {
        mod marketplace_room_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(marketplace_room; sync $make;
                a_service_is_written_with_its_server_image_and_memory,
                a_service_is_written_only_where_its_server_takes_it,
                a_service_holds_its_memory_beside_apps_and_other_services,
                a_service_without_a_server_or_a_memory_holds_nothing,
                a_service_of_any_size_goes_where_the_server_has_not_said_its_memory,
                a_services_memory_goes_to_no_placement_move_spread_or_failover_until_it_is_deleted,
                a_server_is_read_with_what_its_services_hold);
        }
    };
}
