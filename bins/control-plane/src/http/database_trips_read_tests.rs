//! What one read of the database costs its caller, the read and no ping before it, and how often its connection is asked
//! afterwards, which is how long nobody else can have it (decision 0244).

use weft_adapter_postgres::PgStores;
use weft_domain::{GitHubLogin, Member, TeamId, Timestamp};
use weft_ports::{AccountStore, BillingStore};

use super::MOST_CALLS;
use super::relay::{AFTER_A_STATEMENT, GIVEN_BACK_WITH, Relay, Trip, new_database};

/// Counted over many, each once the one before it is given back: a ping more than there should be may come too late for
/// its own read, and is there by the last.
#[tokio::test]
async fn a_read_on_a_connection_just_used_is_one_trip_and_one_ping_after_it() {
    let relay = Relay::to(&new_database("read").await).await;
    let stores = PgStores::connect(&relay.url).await.unwrap();
    let kept = stores.shares().kept();
    let team = TeamId::parse("team_shop").unwrap();
    relay.all_given_back(kept).await;
    // The first time round, each connection prepares the statement.
    for _ in 0..2 {
        relay.take();
        for _ in 0..MOST_CALLS {
            stores.billing(&team).await.unwrap();
            relay.all_given_back(kept).await;
        }
    }
    let made = relay.take();
    assert!(made.trips.iter().all(|trip| matches!(trip, Trip::Ran(_))), "{made:?}");
    assert_eq!(made.trips.len(), MOST_CALLS, "{made:?}");
    assert_eq!(made.pings, MOST_CALLS * usize::from(AFTER_A_STATEMENT), "{made:?}");
}

#[tokio::test]
async fn a_connection_is_asked_twice_at_most_after_a_transaction() {
    let relay = Relay::to(&new_database("transaction").await).await;
    let stores = PgStores::connect(&relay.url).await.unwrap();
    let kept = stores.shares().kept();
    let team = TeamId::parse("team_shop").unwrap();
    relay.all_given_back(kept).await;
    relay.take();
    for number in 0..MOST_CALLS {
        let login = GitHubLogin::parse(&format!("anna{number}")).unwrap();
        let member = Member { login, github_id: None, added_at: Timestamp::from_millis(1) };
        stores.add_member(&team, member).await.unwrap();
        relay.all_given_back(kept).await;
    }
    let made = relay.take();
    let begun = made.trips.iter().filter(|trip| matches!(trip, Trip::Ran(words) if words == "BEGIN")).count();
    assert_eq!(begun, MOST_CALLS, "{made:?}");
    assert!(made.pings <= MOST_CALLS * usize::from(GIVEN_BACK_WITH), "{made:?}");
}
