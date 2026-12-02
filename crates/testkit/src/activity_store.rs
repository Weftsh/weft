//! The `ActivityStore` contract: `weft_testkit::activity_store_contract!((store, guard))`.

use weft_domain::{Activity, Timestamp};
use weft_ports::ActivityStore;

fn entry(at: u64, what: &str, done: bool) -> Activity {
    Activity {
        at: Timestamp::from_millis(at),
        by: "autoscaler".to_owned(),
        what: what.to_owned(),
        why: format!("because of {what}"),
        done,
    }
}

pub async fn keeps_every_entry_and_gives_the_newest_first(store: &impl ActivityStore) {
    assert!(store.recent(10).await.unwrap().is_empty());
    store.record(entry(1, "added srv_a", true)).await.unwrap();
    store.record(entry(2, "would add a server", false)).await.unwrap();
    store.record(entry(2, "added srv_b", true)).await.unwrap();
    assert_eq!(
        store.recent(10).await.unwrap(),
        [entry(2, "added srv_b", true), entry(2, "would add a server", false), entry(1, "added srv_a", true)]
    );
    assert_eq!(store.recent(1).await.unwrap(), [entry(2, "added srv_b", true)]);
}

#[macro_export]
macro_rules! activity_store_contract {
    (async $make:expr, $run:path) => {
        mod activity_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(activity_store; async $make, $run;
                keeps_every_entry_and_gives_the_newest_first);
        }
    };
    ($make:expr) => {
        mod activity_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(activity_store; sync $make;
                keeps_every_entry_and_gives_the_newest_first);
        }
    };
}
