//! The calls that write and make their number on a connection just opened too, as those in `FRESH` do that only read: the
//! pool prepares what they run as it opens one (`crates/adapters/postgres/src/prepared.rs`).

use std::sync::Arc;
use std::time::Duration;

use axum::http::{HeaderName, StatusCode, header};
use tokio::sync::Semaphore;
use tokio::time::timeout;
use weft_adapter_fakes::SequentialIds;
use weft_adapter_postgres::{PgStores, Shares};
use weft_contracts::IDEMPOTENCY_KEY_HEADER;
use weft_domain::{ServerId, TeamId};
use weft_ports::{ChangeFeed, ChangeFeedError, Heard, Listening};
use weft_testkit::time_that_ran::Limit;

use super::super::relay::{Relay, Trip};
use super::super::{teams, verdict_in};
use super::rested::{ANNOUNCED, Feed};
use super::{KEYED, PROMOTE, ROLLBACK, WRITES, World};
use crate::changes::{Changes, HeldFor};
use crate::http::router;
use crate::http::session_tests::send;

const KEY: HeaderName = HeaderName::from_static(IDEMPOTENCY_KEY_HEADER);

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

/// A change feed that tells the others only once it is let.
struct HeldBack {
    feed: Feed,
    lets: Arc<Semaphore>,
}

impl ChangeFeed for HeldBack {
    async fn announce(&self, team: Option<&TeamId>) -> Result<(), ChangeFeedError> {
        self.lets.acquire().await.unwrap().forget();
        self.feed.announce(team).await
    }

    async fn listen(&self, deliver: Arc<dyn Fn(Heard) + Send + Sync>) -> Result<Listening, ChangeFeedError> {
        self.feed.listen(deliver).await
    }
}

/// As the dashboard makes them to the hosted control plane, which tells the others on its database.
#[tokio::test]
async fn with_a_key_they_make_their_number_there_too_and_wait_for_no_other_control_plane_to_be_told() {
    let mut world = World::of(1).await;
    let before = world.state.deployments().list(&world.project).await.unwrap().production.unwrap();
    world.deploys().await;
    let elsewhere = Changes::shared(world.state.projects.change_feed()).await.unwrap();
    let hearing = tokio::spawn(elsewhere.hearing().unwrap());
    let (team, server) = (TeamId::parse("team_octocat").unwrap(), ServerId::parse("srv_elsewhere").unwrap());
    let number = |call| WRITES.iter().find(|row| row.0 == call).unwrap().2;
    let mut wrong = String::new();
    for call in FRESH_WRITES {
        let (_, (method, path), ..) = *WRITES.iter().find(|row| row.0 == call).unwrap();
        let relay = Relay::to(&world.database).await;
        let stores = PgStores::connect_sharing(&relay.url, Shares::default()).await.unwrap();
        let feed = Feed { tells: stores.change_feed(), listens: world.state.projects.change_feed() };
        let lets = Arc::new(Semaphore::new(0));
        let feed = HeldBack { feed, lets: Arc::clone(&lets) };
        let changes = Changes::shared(feed).await.unwrap();
        let app = router(teams::plane_of(&stores, SequentialIds::default()).with_changes(changes.clone()));
        let hold = elsewhere.hold(&team, &server, HeldFor::Work, Duration::from_secs(20));
        relay.take();

        let path = path.replace("{name}", teams::PROJECT).replace("{id}", before.as_str());
        let key = call.replace(' ', "-");
        let headers = [(header::COOKIE, world.keys[0].as_str()), (header::ORIGIN, teams::HERE), (KEY, &key)];
        let sent = send(&app, method.as_str().parse().unwrap(), &path, &headers, None);
        let sent = Limit::of(Duration::from_secs(20))
            .wait_for(sent)
            .await
            .expect("it waits until the others are told");
        assert_eq!(sent.status, StatusCode::OK, "{call}: {}", String::from_utf8_lossy(&sent.body));
        let made = relay.take();
        let counted = ("trips to the database", made.trips.len(), number(call) + number(KEYED));
        wrong.extend(verdict_in(
            "WRITES",
            &format!("{call} with a key, on a fresh connection,"),
            counted,
            &made,
        ));

        // ast-grep-ignore: test-limit-counts-a-halt (a real time, in which none may be told)
        let told = timeout(Duration::from_millis(50), changes.all_told()).await;
        assert!(told.is_err(), "told already");
        lets.add_permits(1);
        changes.all_told().await;
        assert!(relay.take().trips.contains(&Trip::Ran(ANNOUNCED.to_owned())), "{call}: nobody was told");
        assert!(hold.again(None).await.is_some(), "{call}: not heard on another control plane");
    }
    hearing.abort();
    assert!(wrong.is_empty(), "{wrong}");
}
