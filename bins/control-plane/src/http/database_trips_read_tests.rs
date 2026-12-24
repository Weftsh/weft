//! What one read of the database costs its caller: the read, and no ping before it (decision 0244).

use weft_adapter_postgres::PgStores;
use weft_domain::TeamId;
use weft_ports::BillingStore;

use super::MOST_CALLS;
use super::relay::{GIVEN_BACK_WITH, Relay, Trip, new_database};

/// Counted until the connection is back in the pool, so the pings are those it is given back with, after the caller has
/// its answer.
#[tokio::test]
async fn a_read_on_a_connection_just_used_waits_for_one_trip() {
    let relay = Relay::to(&new_database("read").await).await;
    let stores = PgStores::connect(&relay.url).await.unwrap();
    let kept = stores.shares().kept();
    let team = TeamId::parse("team_shop").unwrap();
    for _ in 0..MOST_CALLS {
        relay.all_given_back(kept).await;
        relay.take();
        stores.billing(&team).await.unwrap();
        relay.all_given_back(kept).await;
        let made = relay.take();
        if !made.prepares() {
            assert!(matches!(made.trips.as_slice(), [Trip::Ran(_)]), "{made:?}");
            let given_back = usize::from(GIVEN_BACK_WITH);
            assert_eq!(
                made.pings, given_back,
                "one more than it is given back with is before the read: {made:?}"
            );
            return;
        }
    }
    panic!("the read still prepares its statement after {MOST_CALLS} times");
}
