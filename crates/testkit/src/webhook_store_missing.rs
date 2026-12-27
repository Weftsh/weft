//! The part of the `WebhookStore` contract about which endpoints miss an event, for many teams at once
//! (`specs/tla/OutageEvents.tla`): `weft_testkit::missing_webhooks_contract!((store, guard))`.

use std::time::Duration;

use weft_domain::{TeamId, WebhookDelivery, WebhookDeliveryEnd, WebhookEventType};
use weft_ports::WebhookStore;

use crate::webhook_store::{at, endpoint, queue_event, team};

const OFFLINE: WebhookEventType = WebhookEventType::ServerOffline;

/// Each endpoint that misses one of `told`, beside the message it misses.
async fn missing(store: &impl WebhookStore, told: &[(&TeamId, &str)]) -> Vec<(String, String)> {
    let read = store.missing(OFFLINE, told).await.unwrap();
    let named = |(place, hook): (usize, weft_domain::WebhookEndpoint)| {
        assert_eq!(&hook.team, told[place].0, "an endpoint of the team it happened to");
        (told[place].1.to_owned(), hook.id.to_string())
    };
    read.into_iter().map(named).collect()
}

fn pairs(of: &[(&str, &str)]) -> Vec<(String, String)> {
    of.iter().map(|(msg_id, hook)| ((*msg_id).to_owned(), (*hook).to_owned())).collect()
}

pub async fn each_endpoint_misses_what_happened_to_its_own_team_alone(store: &impl WebhookStore) {
    let deploys = [WebhookEventType::DeployFailed];
    for hook in [
        endpoint("team_a", "whook_a2", &[OFFLINE], true),
        endpoint("team_a", "whook_a1", &[deploys[0], OFFLINE], true),
        endpoint("team_a", "whook_off", &[OFFLINE], false),
        endpoint("team_a", "whook_deploys", &deploys, true),
        endpoint("team_b", "whook_b", &[OFFLINE], true),
        endpoint("team_c", "whook_c", &[OFFLINE], true),
    ] {
        assert!(store.create(&hook).await.unwrap());
    }
    let (a, b, none) = (team("team_a"), team("team_b"), team("team_none"));
    let told = [(&b, "msg_b1"), (&a, "msg_a1"), (&none, "msg_n1"), (&a, "msg_a2")];
    let of_a = |msg_id| [(msg_id, "whook_a1"), (msg_id, "whook_a2")];
    let all = [[("msg_b1", "whook_b")].as_slice(), &of_a("msg_a1"), &of_a("msg_a2")].concat();
    assert_eq!(missing(store, &told).await, pairs(&all), "in the order they were told");
    assert_eq!(missing(store, &[]).await, []);
}

/// Taken for missing once it was sent, an event would be sent again at every look.
pub async fn what_waits_was_sent_or_was_given_up_is_not_missing(store: &impl WebhookStore) {
    let hook = endpoint("team_a", "whook_a", &[OFFLINE], true);
    let other = endpoint("team_a", "whook_b", &[OFFLINE], true);
    store.create(&hook).await.unwrap();
    store.create(&other).await.unwrap();
    let ends = [
        ("msg_sent", Some(WebhookDeliveryEnd::Sent { at: at(2), status_code: 200 })),
        ("msg_gave_up", Some(WebhookDeliveryEnd::GaveUp { error: "a day".to_owned() })),
        (
            "msg_failed",
            Some(WebhookDeliveryEnd::Retry { due: at(9), status_code: None, error: "no".to_owned() }),
        ),
        ("msg_waits", None),
    ];
    for (msg_id, end) in ends {
        queue_event(store, &hook, OFFLINE, msg_id, 1).await;
        let Some(end) = end else { continue };
        let claimed: Vec<WebhookDelivery> = store.claim(at(1), Duration::from_secs(30), 1).await.unwrap();
        assert_eq!(claimed[0].msg_id, msg_id);
        assert!(store.end(&claimed[0], end).await.unwrap());
    }
    let a = team("team_a");
    let told = ["msg_sent", "msg_gave_up", "msg_failed", "msg_waits", "msg_lost"].map(|msg_id| (&a, msg_id));
    let mut expected = pairs(&told.map(|(_, msg_id)| (msg_id, "whook_b")));
    expected.insert(4, ("msg_lost".to_owned(), "whook_a".to_owned()));
    assert_eq!(missing(store, &told).await, expected, "the other has none of them");
}

#[macro_export]
macro_rules! missing_webhooks_contract {
    (async $make:expr, $run:path) => {
        mod missing_webhooks_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(webhook_store_missing; async $make, $run;
                each_endpoint_misses_what_happened_to_its_own_team_alone,
                what_waits_was_sent_or_was_given_up_is_not_missing);
        }
    };
    ($make:expr) => {
        mod missing_webhooks_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(webhook_store_missing; sync $make;
                each_endpoint_misses_what_happened_to_its_own_team_alone,
                what_waits_was_sent_or_was_given_up_is_not_missing);
        }
    };
}
