//! The part of the `WebhookStore` contract about an address kept before it would be refused. `webhook_store_contract!`
//! runs it with the rest.

use weft_domain::{WebhookChange, WebhookEventType, WebhookUrl};
use weft_ports::WebhookStore;

use crate::webhook_store::{at, endpoint};

/// What `WebhookUrl::parse` refuses grew after some were kept: such a webhook was on no list, and counted still.
pub async fn an_address_no_longer_taken_is_shown_changed_and_removed(store: &impl WebhookStore) {
    let listens = [WebhookEventType::DeploySucceeded];
    let long = format!("https://hooks.example.com/weft?token={}", "a".repeat(3_000));
    for url in [
        long.as_str(),
        "https://hooks.example.com/a b?c=\"<d>",
        "https://hooks.example.com/a\u{85}b?c=\u{a0}\u{2028}",
        "https://10.0.0.1/weft",
        "https://localhost/weft",
        "https://hooks.example.com:0/weft",
    ] {
        assert!(WebhookUrl::parse(url).is_err(), "{url}");
        let mut hook = endpoint("team_a", "whook_a", &listens, true);
        hook.url = WebhookUrl::kept(url).unwrap();
        store.create(&hook).await.unwrap();
        assert_eq!(store.list(&hook.team).await.unwrap(), [hook.clone()], "{url}");
        assert_eq!(store.listening(&hook.team, listens[0]).await.unwrap(), [hook.clone()], "{url}");
        assert_eq!(store.get(&hook.team, &hook.id).await.unwrap(), Some(hook.clone()), "{url}");
        let off = WebhookChange { enabled: Some(false), ..WebhookChange::default() };
        let changed = store.change(&hook.team, &hook.id, &off, at(2)).await.unwrap().unwrap();
        assert_eq!((changed.url, changed.enabled), (hook.url, false));
        assert!(store.delete(&hook.team, &hook.id).await.unwrap());
    }
}
