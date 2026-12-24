//! What a store of servers, placements, moves and spreads does with a project that was deleted (decision 0193,
//! `specs/tla/GoneProject.tla`): a request that read the project before it went writes nothing for it after. How a
//! project is deleted is the store's own, so its test deletes one, then calls this.

use weft_domain::{
    AgentReport, EnvTarget, Move, MoveCause, MoveId, MovePhase, Placement, ProjectId, ServerId, Spread,
    SpreadPhase, TeamId, Timestamp,
};
use weft_ports::{MoveStore, ServerStore, SpreadStore};

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

fn at(ms: u64) -> Timestamp {
    Timestamp::from_millis(ms)
}

/// `project`'s production on srv_1, as a server's claim places it.
pub fn placement(project: &ProjectId) -> Placement {
    Placement {
        project: project.clone(),
        environment: EnvTarget::Production,
        server: server("srv_1"),
        memory_mb: 512,
        placed_at: at(2),
    }
}

/// The move of `project`'s production from srv_1 to srv_2, as a drain books it.
pub fn booking(project: &ProjectId) -> Move {
    Move {
        id: MoveId::parse(&format!("mov_{project}")).unwrap(),
        team: TeamId::first(),
        project: project.clone(),
        environment: EnvTarget::Production,
        from: server("srv_1"),
        to: server("srv_2"),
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

/// The spread of `project`'s production to srv_2, as the autoscaler asks for it.
pub fn spreading(project: &ProjectId) -> Spread {
    Spread {
        team: TeamId::first(),
        project: project.clone(),
        server: server("srv_2"),
        memory_mb: 512,
        phase: SpreadPhase::Starting,
        made_at: at(5),
        left_at: None,
    }
}

/// srv_1, srv_2 and srv_3 of the first team call in, with room for a few apps.
pub async fn servers(store: &impl ServerStore) {
    for id in ["srv_1", "srv_2", "srv_3"] {
        let report = AgentReport::new("0.1.0", Some(4096));
        assert!(store.seen(&server(id), &TeamId::first(), &report, at(100)).await.unwrap());
    }
}

/// Nothing is written for `deleted`, which the store has deleted, and `kept` is placed, spread and moved as before.
pub async fn writes_nothing_for_a_deleted_project(
    store: &(impl ServerStore + MoveStore + SpreadStore),
    deleted: &ProjectId,
    kept: &ProjectId,
) {
    servers(store).await;
    assert_eq!(written(store, deleted).await, [false; 4]);
    assert_eq!(store.placements().await.unwrap(), []);
    assert_eq!(store.moving().await.unwrap(), []);
    assert_eq!(store.spreads().await.unwrap(), []);
    assert_eq!(written(store, kept).await, [true; 4]);
}

/// Whether `project` was placed, placed regardless of room, spread to srv_2, and booked to move to srv_3.
async fn written(store: &(impl ServerStore + MoveStore + SpreadStore), project: &ProjectId) -> [bool; 4] {
    let elsewhere = Move { to: server("srv_3"), ..booking(project) };
    [
        store.place(placement(project)).await.unwrap().is_some(),
        store.place_regardless(placement(project)).await.unwrap().is_some(),
        store.spread(spreading(project), at(50)).await.unwrap(),
        store.book(elsewhere).await.unwrap(),
    ]
}
