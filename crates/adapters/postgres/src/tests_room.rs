//! Real concurrency for the last room on a server (`RoomOn` in `specs/tla/Moves.tla`): control planes placing new apps
//! on it, handing deploys more of it, booking moves onto it and giving it marketplace services at once never give it more
//! than it has, as `MovesMC.must-fail-unbooked.cfg` and `PlacementMC.must-fail-uncounted.cfg` do.

use weft_domain::marketplace::MarketplaceService;
use weft_domain::{
    AgentReport, EnvTarget, MemoryFigure, MemoryFigures, Move, MoveCause, MoveId, MovePhase, NotHanded,
    Placement, ProjectId, RevisionId, ServerId, TeamId, Timestamp, Wants,
};
use weft_ports::{FigureStore, MarketplaceStore, MarketplaceStoreError, MoveStore, ServerStore};

use super::failover::waiting_on_a_lock;
use super::{PgStores, fresh, run};

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

fn app(project: &str, on: &str) -> Placement {
    Placement {
        project: ProjectId::parse(project).unwrap(),
        environment: EnvTarget::Production,
        server: server(on),
        memory_mb: 512,
        placed_at: Timestamp::from_millis(2),
    }
}

async fn calls(stores: &PgStores, id: &str, memory_mb: u64) {
    let report = AgentReport::new("0.1.0", Some(memory_mb));
    assert!(stores.seen(&server(id), &TeamId::first(), &report, Timestamp::from_millis(1)).await.unwrap());
}

/// The move of the app `placed` onto srv_room.
fn moves(name: &str, placed: &Placement) -> Move {
    Move {
        id: MoveId::parse(name).unwrap(),
        team: TeamId::first(),
        project: placed.project.clone(),
        environment: placed.environment,
        from: placed.server.clone(),
        to: server("srv_room"),
        memory_mb: placed.memory_mb,
        phase: MovePhase::Booked,
        cause: MoveCause::Drain,
        booked_at: Timestamp::from_millis(5),
        changed_at: Timestamp::from_millis(5),
        names_at: None,
        led_at: None,
        why: None,
    }
}

/// Two transactions for the last 512 MB, a placement's and a booking's: the second waits for the first to commit, and
/// then counts what it took, whichever of them it is.
#[test]
fn of_a_placement_and_a_move_that_want_the_last_room_at_once_one_gets_it() {
    for places_first in [true, false] {
        run(async {
            let (stores, ()) = fresh().await;
            calls(&stores, "srv_1", 4096).await;
            calls(&stores, "srv_room", 600).await;
            let shop = app("shop", "srv_1");
            stores.place(shop.clone()).await.unwrap();
            // The first, as `place` or `book` does it: it holds the pool's lock with its row written, not committed.
            let mut first = crate::pool::locked(&stores).await.unwrap();
            let write = if places_first {
                "INSERT INTO placements (project, environment, server, memory_mb, placed_at) \
                 VALUES ('new', 'production', 'srv_room', 512, 3)"
            } else {
                "INSERT INTO moves (id, team, project, environment, from_server, to_server, memory_mb, phase, cause, \
                 booked_at, changed_at) SELECT 'mov_1', team, 'shop', 'production', 'srv_1', 'srv_room', 512, \
                 'booked', 'drain', 3, 3 FROM servers WHERE id = 'srv_1'"
            };
            assert_eq!(sqlx::query(write).execute(&mut *first).await.unwrap().rows_affected(), 1);
            let second = tokio::spawn({
                let stores = stores.clone();
                async move {
                    if places_first {
                        stores.book(moves("mov_1", &shop)).await.unwrap()
                    } else {
                        stores.place(app("new", "srv_room")).await.unwrap().is_some()
                    }
                }
            });
            while !second.is_finished() && !waiting_on_a_lock(&stores).await {
                tokio::task::yield_now().await;
            }
            first.commit().await.unwrap();
            assert!(!second.await.unwrap(), "88 MB are left (the placement first: {places_first})");
        });
    }
}

/// `RoomKept` in `specs/tla/Placement.tla`: a service and an app that both want the last 512 MB. The second waits for the
/// first to commit, and then counts what it took, whichever of them it is.
#[test]
fn of_a_service_and_an_app_that_want_the_last_room_at_once_one_gets_it() {
    for service_first in [true, false] {
        run(async {
            let (stores, ()) = fresh().await;
            let report = AgentReport { runs_services: true, ..AgentReport::new("0.1.0", Some(600)) };
            let called = Timestamp::from_millis(1);
            assert!(stores.seen(&server("srv_room"), &TeamId::first(), &report, called).await.unwrap());
            // The first, as `create` or `place` does it: it holds the pool's lock with its row written, not committed.
            let mut first = crate::pool::locked(&stores).await.unwrap();
            let write = if service_first {
                "INSERT INTO marketplace_services (id, team, name, template, status, server, sealed_password, \
                 created_at, memory_mb) SELECT 'svc_1', team, 'db', 'neon', 'provisioning', id, '', 3, 512 \
                 FROM servers WHERE id = 'srv_room'"
            } else {
                "INSERT INTO placements (project, environment, server, memory_mb, placed_at) \
                 VALUES ('new', 'production', 'srv_room', 512, 3)"
            };
            assert_eq!(sqlx::query(write).execute(&mut *first).await.unwrap().rows_affected(), 1);
            let second = tokio::spawn({
                let stores = stores.clone();
                async move {
                    if service_first {
                        assert_eq!(stores.place(app("new", "srv_room")).await.unwrap(), None);
                    } else {
                        let db = MarketplaceService {
                            team: TeamId::first(),
                            server: Some(server("srv_room")),
                            memory_mb: Some(512),
                            ..weft_testkit::marketplace_store::service("team_a", "db", "svc_1")
                        };
                        assert_eq!(stores.create(db).await, Err(MarketplaceStoreError::NoRoom));
                    }
                }
            });
            while !second.is_finished() && !waiting_on_a_lock(&stores).await {
                tokio::task::yield_now().await;
            }
            first.commit().await.unwrap();
            second.await.unwrap();
        });
    }
}

/// `AppMemoryMC.must-fail-unlocked.cfg`: a deploy that is handed more memory waits for the one before it to commit, and
/// then counts what that took.
#[test]
fn a_deploy_that_wants_the_last_room_waits_for_the_one_that_takes_it() {
    run(async {
        let (stores, ()) = fresh().await;
        let report = AgentReport { takes_memory: true, ..AgentReport::new("0.1.0", Some(2560)) };
        let called = Timestamp::from_millis(1);
        assert!(stores.seen(&server("srv_room"), &TeamId::first(), &report, called).await.unwrap());
        for name in ["shop", "blog"] {
            stores.place(app(name, "srv_room")).await.unwrap().unwrap();
        }
        // blog's, as `hand_memory` does it: it holds the pool's lock with its figure written, not committed.
        let mut first = crate::pool::locked(&stores).await.unwrap();
        let more = "UPDATE placements SET memory_mb = 2048 WHERE project = 'blog'";
        assert_eq!(sqlx::query(more).execute(&mut *first).await.unwrap().rows_affected(), 1);
        let production = MemoryFigure::parse("2048").unwrap();
        let wants = Wants {
            project: ProjectId::parse("shop").unwrap(),
            environment: EnvTarget::Production,
            server: server("srv_room"),
            deploy: RevisionId::parse("rev_1").unwrap(),
            made_at: Timestamp::from_millis(5),
            figures: MemoryFigures { production, ..MemoryFigures::default() },
        };
        let second = tokio::spawn({
            let stores = stores.clone();
            async move { stores.hand_memory(&wants, &|_| None).await.unwrap() }
        });
        while !second.is_finished() && !waiting_on_a_lock(&stores).await {
            tokio::task::yield_now().await;
        }
        first.commit().await.unwrap();
        assert_eq!(second.await.unwrap(), Err(NotHanded::NoRoom { room_mb: 512 }));
    });
}

#[test]
fn control_planes_placing_and_booking_at_once_never_give_a_server_more_than_its_room() {
    run(async {
        let (stores, ()) = fresh().await;
        calls(&stores, "srv_room", 512).await;
        let mut placed = Vec::new();
        for n in 1..=10 {
            calls(&stores, &format!("srv_{n}"), 4096).await;
            let running = app(&format!("app{n}"), &format!("srv_{n}"));
            placed.push(stores.place(running).await.unwrap().unwrap());
        }
        let tasks: Vec<_> = placed
            .into_iter()
            .enumerate()
            .flat_map(|(n, running)| {
                let (placing, booking) = (stores.clone(), stores.clone());
                let new = app(&format!("new{n}"), "srv_room");
                [
                    tokio::spawn(async move { placing.place(new).await.unwrap().is_some() }),
                    tokio::spawn(
                        async move { booking.book(moves(&format!("mov_{n}"), &running)).await.unwrap() },
                    ),
                ]
            })
            .collect();
        let mut landed = 0;
        for task in tasks {
            landed += usize::from(task.await.unwrap());
        }
        let there =
            stores.placements().await.unwrap().iter().filter(|p| p.server == server("srv_room")).count();
        let booked = stores.moving().await.unwrap().len();
        assert_eq!((landed, there + booked), (1, 1), "srv_room has room for one app of 512 MB");
    });
}
