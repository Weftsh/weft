//! The calls that write and make their number on a connection just opened too, as those in `FRESH` do that only read: the
//! pool prepares what they run as it opens one (`crates/adapters/postgres/src/prepared.rs`).

use axum::http::{StatusCode, header};

use super::super::relay::Relay;
use super::super::{teams, verdict_in};
use super::{PROMOTE, ROLLBACK, WRITES, World};
use crate::http::router;
use crate::http::session_tests::send;

const FRESH_WRITES: [&str; 2] = [PROMOTE, ROLLBACK];

#[tokio::test]
async fn a_promote_and_a_rollback_make_their_number_on_a_connection_just_opened() {
    let mut world = World::of(1).await;
    let before = world.state.deployments().list(&world.project).await.unwrap().production.unwrap();
    world.deploys().await;
    let mut wrong = String::new();
    for call in FRESH_WRITES {
        let (_, (method, path), number, _) = *WRITES.iter().find(|row| row.0 == call).unwrap();
        // A control plane of its own, which nobody has asked anything.
        let relay = Relay::to(&world.database).await;
        let app = router(teams::plane(&relay.url).await);
        relay.take();
        let path = path.replace("{name}", teams::PROJECT).replace("{id}", before.as_str());
        let headers = [(header::COOKIE, world.keys[0].as_str()), (header::ORIGIN, teams::HERE)];
        let sent = send(&app, method.as_str().parse().unwrap(), &path, &headers, None).await;
        assert_eq!(sent.status, StatusCode::OK, "{call}: {}", String::from_utf8_lossy(&sent.body));
        let made = relay.take();
        let counted = ("trips to the database", made.trips.len(), number);
        wrong.extend(verdict_in("WRITES", &format!("{call}, on a fresh connection,"), counted, &made));
    }
    assert!(wrong.is_empty(), "{wrong}");
}
