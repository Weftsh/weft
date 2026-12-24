//! The `Analytics` contract: `weft_testkit::analytics_contract!((analytics, guard))`. Its events are by
//! `weft-contract` and dated 1970, so a real project's can be found and left out (decision 0125).

use std::collections::BTreeMap;

use weft_domain::{Captured, Timestamp};
use weft_ports::Analytics;

pub fn event(name: &str) -> Captured {
    Captured {
        event: name.to_owned(),
        distinct_id: "weft-contract".to_owned(),
        properties: BTreeMap::from([("utm_source".to_owned(), "x".to_owned())]),
        numbers: BTreeMap::from([("took_ms".to_owned(), 12)]),
        at: Timestamp::from_millis(1_000),
    }
}

pub async fn takes_a_batch_of_events(analytics: &impl Analytics) {
    analytics.capture(vec![event("signed_in"), event("projects.create")]).await.unwrap();
}

pub async fn takes_an_empty_batch(analytics: &impl Analytics) {
    analytics.capture(Vec::new()).await.unwrap();
}

#[macro_export]
macro_rules! analytics_contract {
    (async $make:expr, $run:path) => {
        mod analytics_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(analytics; async $make, $run; takes_a_batch_of_events, takes_an_empty_batch);
        }
    };
    ($make:expr) => {
        mod analytics_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(analytics; sync $make; takes_a_batch_of_events, takes_an_empty_batch);
        }
    };
}
