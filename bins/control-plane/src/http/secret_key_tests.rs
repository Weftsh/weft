//! A change of the secret key through the control plane's own stores (decision 0176): what one control plane sealed,
//! another switched to the next key reads, seals again, and leaves for a control plane holding the new key alone.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_application::rekey::Tally;
use weft_ports::SealedKind;

use super::router;
use super::tests::{State, authed, state};
use crate::rekeying;
use crate::secret_keys::{BEFORE, SecretKeys};

const OLD: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const NEW: &str = "2222222222222222222222222222222222222222222222222222222222222222";

fn keys(key: &str, beside: &[(&str, &str)]) -> SecretKeys {
    let found =
        |name: &str| beside.iter().find(|(set, _)| *set == name).map(|(_, value)| (*value).to_owned());
    SecretKeys::from_env(Some(key), found).unwrap().unwrap()
}

/// A control plane on the old key alone, with a variable it sealed for production and for previews.
async fn sealed_under_the_old_key() -> State {
    let old = state().with_secret_keys(keys(OLD, &[]));
    let app = router(old.clone());
    let shop = json!({"name": "shop", "repo": "acme/shop"});
    assert_eq!(authed(&app, Method::POST, "/v1/projects", Some(shop)).await.0, StatusCode::CREATED);
    let greeting = Some(json!({"value": "hello"}));
    assert!(authed(&app, Method::PUT, "/v1/projects/shop/env/GREETING", greeting).await.0.is_success());
    old
}

async fn tally(state: &State, kind: SealedKind) -> Tally {
    let keys = state.secret_keys.clone().unwrap();
    let standing = rekeying::standing(state, &keys.sealer).await.unwrap();
    standing.into_iter().find(|(of, _)| *of == kind).map(|(_, tally)| tally).unwrap()
}

async fn greeting(state: &State) -> Value {
    let (status, values) =
        authed(&router(state.clone()), Method::GET, "/v1/projects/shop/env/values/production", None).await;
    assert_eq!(status, StatusCode::OK, "{values}");
    values
}

#[tokio::test]
async fn a_switched_control_plane_seals_every_value_again_under_the_new_key() {
    let old = sealed_under_the_old_key().await;
    let switched = old.clone().with_secret_keys(keys(NEW, &[(BEFORE, OLD)]));
    assert_eq!(tally(&switched, SealedKind::Variables).await, Tally { leaving: 2, ..Tally::default() });
    assert_eq!(greeting(&switched).await, greeting(&old).await);

    let ring = switched.secret_keys.clone().unwrap();
    let passed = rekeying::pass(&switched, &ring.sealer).await;
    let variables = passed.iter().find(|(kind, _)| *kind == SealedKind::Variables).unwrap().1;
    assert_eq!((variables.resealed, variables.changed, variables.unopenable), (2, 0, 0));
    assert_eq!(tally(&switched, SealedKind::Variables).await, Tally { kept: 2, ..Tally::default() });

    let settled = old.clone().with_secret_keys(keys(NEW, &[]));
    assert_eq!(tally(&settled, SealedKind::Variables).await, Tally { kept: 2, ..Tally::default() });
    assert!(greeting(&settled).await.to_string().contains("hello"));
}

#[tokio::test]
async fn a_control_plane_holding_no_key_a_value_is_under_does_not_start() {
    let old = sealed_under_the_old_key().await;
    let ended_too_early = old.clone().with_secret_keys(keys(NEW, &[]));
    assert_eq!(
        tally(&ended_too_early, SealedKind::Variables).await,
        Tally { unopenable: 2, ..Tally::default() }
    );
    let keys_held = ended_too_early.secret_keys.clone().unwrap();
    let standing = rekeying::standing(&ended_too_early, &keys_held.sealer).await.unwrap();
    let refused = rekeying::said(&keys_held, &standing).unwrap_err();
    assert!(refused.starts_with("2 variables are sealed under no key this control plane holds"), "{refused}");

    let accepting_the_wrong_key = old.with_secret_keys(keys(NEW, &[(crate::secret_keys::NEXT, OLD)]));
    assert_eq!(
        tally(&accepting_the_wrong_key, SealedKind::Variables).await,
        Tally { kept: 2, ..Tally::default() }
    );
}
