//! What keeping one uptime check costs: every production is checked once a minute, so nearly every check tells its team
//! nothing, and each trip of those is paid once a minute for every production.

use weft_adapter_postgres::PgStores;
use weft_domain::{Check, ProjectId, UptimeChange};
use weft_ports::{Recorded, TellsOfUptime};
use weft_testkit::tells_of_servers::word;
use weft_testkit::uptime_store::{answered, failed};

use super::MOST_CALLS;
use super::relay::{Counted, GIVEN_BACK_WITH, Relay, Trip, new_database};

/// Keeps `check`, which changes nothing, and says what that cost, the connection given back.
async fn kept(relay: &Relay, stores: &PgStores, project: &ProjectId, check: &Check) -> Counted {
    let kept = stores.shares().kept();
    relay.all_given_back(kept).await;
    relay.take();
    assert_eq!(stores.record(stores, project, check, None).await.unwrap(), Recorded::Kept(None));
    relay.all_given_back(kept).await;
    relay.take()
}

/// Keeps `check`, which takes production down, with its word.
async fn goes_down(stores: &PgStores, project: &ProjectId, check: &Check) {
    let Recorded::Untold { change, .. } = stores.record(stores, project, check, None).await.unwrap() else {
        panic!("a change is kept only with its word");
    };
    assert!(matches!(change, UptimeChange::Down { .. }));
    let told = (change, word(check.at.as_millis(), "down"));
    stores.record(stores, project, check, Some(&told)).await.unwrap();
}

#[tokio::test]
async fn a_check_that_changes_nothing_is_kept_in_one_statement() {
    let relay = Relay::to(&new_database("uptime").await).await;
    let stores = PgStores::connect(&relay.url).await.unwrap();
    for n in 0..MOST_CALLS {
        let shop = ProjectId::parse(&format!("prj_shop{n}")).unwrap();
        stores.record(&stores, &shop, &answered(1, 200), None).await.unwrap();
        let mut made = Vec::new();
        for (what, check) in [
            ("up and answered", answered(2, 200)),
            ("up with a first failure", failed(3, "connection refused")),
            ("up after one failure and answered", answered(4, 404)),
        ] {
            made.push((what, kept(&relay, &stores, &shop, &check).await));
        }
        stores.record(&stores, &shop, &answered(5, 502), None).await.unwrap();
        goes_down(&stores, &shop, &answered(6, 502)).await;
        made.push(("down and failed again", kept(&relay, &stores, &shop, &answered(7, 502)).await));
        if made.iter().any(|(_, made)| made.prepares()) {
            continue;
        }
        for (what, made) in made {
            let one = matches!(made.trips.as_slice(), [Trip::Ran(words)] if words != "BEGIN");
            assert!(one, "{what}: {made:?}");
            // How often exactly is held by `database_trips_read_tests.rs`: here, no more than any call's connection.
            assert!(made.pings <= usize::from(GIVEN_BACK_WITH), "{what}: {made:?}");
        }
        return;
    }
    panic!("a check still prepares a statement after {MOST_CALLS} projects");
}
