//! A change of the secret key through the control plane's own stores (decision 0176): what one control plane sealed,
//! another switched to the next key reads, seals again, and leaves for a control plane holding the new key alone.

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_adapter_crypto::key_id;
use weft_application::marketplace::password_context;
use weft_application::rekey::Tally;
use weft_application::{AppKeys, ServerKeys};
use weft_contracts::SERVER_KEY_HEADER;
use weft_domain::marketplace::{MarketplaceName, MarketplaceService, ServiceStatus, TemplateId};
use weft_domain::{ServerId, ServiceId, TeamId, Timestamp};
use weft_ports::{KeyedServers, MarketplaceStore, SealedKind};

use super::router;
use super::tests::{AGENT_TOKEN, State, TOKEN, authed, call, state};
use crate::rekeying;
use crate::secret_keys::{BEFORE, NEXT, SecretKeys};

pub(super) const OLD: &str = "1111111111111111111111111111111111111111111111111111111111111111";
pub(super) const NEW: &str = "2222222222222222222222222222222222222222222222222222222222222222";
const NEXT_ONE: &str = "3333333333333333333333333333333333333333333333333333333333333333";

pub(super) fn keys(key: &str, beside: &[(&str, &str)]) -> SecretKeys {
    let found =
        |name: &str| beside.iter().find(|(set, _)| *set == name).map(|(_, value)| (*value).to_owned());
    SecretKeys::from_env(Some(key), found).unwrap().unwrap()
}

/// A control plane on the old key alone, with a variable it sealed for production and for previews.
pub(super) async fn sealed_under_the_old_key() -> State {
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

/// Keeps a marketplace service, its password sealed as provisioning seals it, and gives it a bucket to be backed up to.
async fn with_a_backed_up_service(state: &State) {
    let id = ServiceId::parse("svc_1").unwrap();
    let service = MarketplaceService {
        team: TeamId::first(),
        name: MarketplaceName::parse("shop-db").unwrap(),
        template: TemplateId::parse("neon").unwrap(),
        status: ServiceStatus::Running,
        server: Some(ServerId::parse("srv_1").unwrap()),
        port: Some(5432),
        sealed_password: state.sealer.seal("pw", &password_context(&id)),
        links: Default::default(),
        created_at: Timestamp::from_millis(1),
        detail: None,
        id,
    };
    state.marketplace.create(service).await.unwrap();
    let bucket = json!({"endpoint": "https://s3.example.com", "region": "auto", "bucket": "backups",
        "access_key": "AKIAEXAMPLE", "secret": "secret-key-value"});
    let path = "/v1/marketplace/services/shop-db/backup";
    let (status, said) = authed(&router(state.clone()), Method::PUT, path, Some(bucket)).await;
    assert_eq!(status, StatusCode::OK, "{said}");
}

#[tokio::test]
async fn a_change_of_the_key_takes_marketplace_services_secrets_along() {
    let old = state().with_secret_keys(keys(OLD, &[]));
    with_a_backed_up_service(&old).await;
    let ended_too_early = old.clone().with_secret_keys(keys(NEW, &[]));
    let held = ended_too_early.secret_keys.clone().unwrap();
    let refused = rekeying::said(&held, &rekeying::standing(&ended_too_early, &held.sealer).await.unwrap())
        .unwrap_err();
    assert!(
        refused.starts_with("1 service password and 1 backup secret are sealed under no key"),
        "{refused}"
    );

    let switched = old.clone().with_secret_keys(keys(NEW, &[(BEFORE, OLD)]));
    for kind in [SealedKind::ServicePasswords, SealedKind::BackupSecrets] {
        assert_eq!(tally(&switched, kind).await, Tally { leaving: 1, ..Tally::default() }, "{kind:?}");
    }
    rekeying::pass(&switched, &switched.secret_keys.clone().unwrap().sealer).await;
    for kind in [SealedKind::ServicePasswords, SealedKind::BackupSecrets] {
        assert_eq!(tally(&ended_too_early, kind).await, Tally { kept: 1, ..Tally::default() }, "{kind:?}");
    }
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

    let accepting_the_wrong_key = old.with_secret_keys(keys(NEW, &[(NEXT, OLD)]));
    assert_eq!(
        tally(&accepting_the_wrong_key, SealedKind::Variables).await,
        Tally { kept: 2, ..Tally::default() }
    );
}

/// srv_1's key, as a control plane on `key` alone signs it.
pub(super) fn server_key(key: &str) -> String {
    let ring = keys(key, &[]);
    ServerKeys { auth: ring.server_keys.as_ref() }.issue(&TeamId::first(), &ServerId::parse("srv_1").unwrap())
}

/// srv_1 asks for a build with `key`: how it was answered, the build it was handed, and the key handed back to it.
pub(super) async fn claimed(app: &axum::Router, key: &str) -> (StatusCode, Value, Option<String>) {
    claimed_as(app, key, None).await
}

/// A claim for `srv_1` with `key`, signed with `agent`'s key pair at the test clock's time when given (decision 0181).
pub(super) async fn claimed_as(
    app: &axum::Router,
    key: &str,
    agent: Option<&weft_adapter_crypto::Ed25519Signer>,
) -> (StatusCode, Value, Option<String>) {
    let (path, body, bearer) =
        ("/v1/agent/claim", json!({"server": "srv_1"}).to_string(), format!("Bearer {key}"));
    let signed = agent.map(|agent| {
        super::call_signature::tests::sign(agent, "POST", path, body.as_bytes(), &bearer, 1_000)
    });
    let request = Request::post(path).header(header::AUTHORIZATION, &bearer);
    let request =
        signed.into_iter().flatten().fold(request, |request, (name, value)| request.header(name, value));
    let request = request.header(header::CONTENT_TYPE, "application/json").body(Body::from(body)).unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let handed = response.headers().get(SERVER_KEY_HEADER).map(|value| value.to_str().unwrap().to_owned());
    let body = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null), handed)
}

#[tokio::test]
async fn a_switched_control_plane_hands_a_server_calling_with_its_old_key_its_new_one() {
    let (old, new) = (server_key(OLD), server_key(NEW));
    let switched = router(state().with_secret_keys(keys(NEW, &[(BEFORE, OLD)])));
    let (status, _, handed) = claimed(&switched, &old).await;
    assert_eq!(
        (status, handed.as_deref()),
        (StatusCode::OK, Some(new.as_str())),
        "its key under the new key"
    );
    assert_eq!(claimed(&switched, &new).await.2, None, "a server on the new key is handed nothing");
    let forged = ServerKeys { auth: keys(NEXT_ONE, &[]).server_keys.as_ref() }
        .issue(&TeamId::first(), &ServerId::parse("srv_1").unwrap());
    let (status, _, handed) = claimed(&switched, &forged).await;
    assert_eq!((status, handed), (StatusCode::UNAUTHORIZED, None), "a key it never signed gets nothing");

    let accepting = router(state().with_secret_keys(keys(OLD, &[(NEXT, NEW)])));
    for key in [&old, &new] {
        let (status, _, handed) = claimed(&accepting, key).await;
        assert_eq!(
            (status, handed),
            (StatusCode::OK, None),
            "accepted, and nothing handed before the switch"
        );
    }
}

/// An install key made before the switch (decision 0180) is answered with the server's key under the new key.
#[tokio::test]
async fn a_switched_control_plane_answers_an_install_key_made_before_the_switch_with_the_new_key() {
    let install = ServerKeys { auth: keys(OLD, &[]).server_keys.as_ref() }.issue_install(
        &TeamId::first(),
        &ServerId::parse("srv_1").unwrap(),
        5,
    );
    let switched = router(state().with_secret_keys(keys(NEW, &[(BEFORE, OLD)])));
    let agent = weft_adapter_crypto::Ed25519Signer::ephemeral();
    let (status, _, handed) = claimed_as(&switched, &install, Some(&agent)).await;
    assert_eq!((status, handed), (StatusCode::OK, Some(server_key(NEW))));
}

#[tokio::test]
async fn each_server_is_counted_by_the_key_it_last_called_with() {
    let state = state().with_secret_keys(keys(NEW, &[(BEFORE, OLD)]));
    let app = router(state.clone());
    let new_key = key_id(NEW).unwrap();
    let off = || async { state.servers.servers_off(&new_key).await.unwrap().len() };
    let (old, new) = (server_key(OLD), server_key(NEW));
    claimed(&app, &new).await;
    assert_eq!(
        off().await,
        1,
        "srv_1's first call made its record, before which there was nothing to write on"
    );
    claimed(&app, &new).await;
    assert_eq!(off().await, 0, "srv_1 called with its key under the new key");
    claimed(&app, &old).await;
    assert_eq!(off().await, 1, "and then with its old one again, which a record written once would miss");
    claimed(&app, &new).await;
    assert_eq!(off().await, 0);
}

/// srv_1 builds `branch` of `shop` and reports it built: the app's key the build was given.
pub(super) async fn built(app: &axum::Router, server: &str, branch: &str) -> String {
    let deploy = json!({"branch": branch});
    let (status, made) =
        call(app, Method::POST, "/v1/projects/shop/deployments", Some(deploy), Some(TOKEN)).await;
    assert!(status.is_success(), "{made}");
    let (status, claimed, _) = claimed(app, server).await;
    assert_eq!(status, StatusCode::OK, "{claimed}");
    let job = claimed["job"]["id"].as_str().unwrap();
    let done = json!({"server": "srv_1", "succeeded": true});
    let (status, _) =
        call(app, Method::POST, &format!("/v1/agent/jobs/{job}/report"), Some(done), Some(server)).await;
    assert_eq!(status, StatusCode::OK);
    claimed["job"]["work"]["env"]["WEFT_TOKEN"].as_str().unwrap().to_owned()
}

/// The app's key a delivery of a job queued for `shop` now carries.
async fn delivered(app: &axum::Router, server: &str) -> String {
    let job = json!({"path": "/api/email"});
    assert_eq!(
        call(app, Method::POST, "/v1/projects/shop/jobs", Some(job), Some(TOKEN)).await.0,
        StatusCode::OK
    );
    let claim = json!({"server": "srv_1", "most": 8});
    let (_, claimed) = call(app, Method::POST, "/v1/agent/deliveries/claim", Some(claim), Some(server)).await;
    let delivery = &claimed["deliveries"][0];
    let done = json!({"server": "srv_1", "attempt": 1, "status": 200});
    let report = format!("/v1/agent/deliveries/{}/report", delivery["job"].as_str().unwrap());
    call(app, Method::POST, &report, Some(done), Some(server)).await;
    delivery["key"].as_str().unwrap().to_owned()
}

fn signed_under(key: &str, app_key: &str) -> bool {
    AppKeys { auth: keys(key, &[]).app_keys.as_ref() }.check(app_key).is_some()
}

#[tokio::test]
async fn an_app_keeps_its_key_and_its_jobs_until_it_is_deployed_again_under_the_new_key() {
    let old = state().with_secret_keys(keys(OLD, &[]));
    let before = router(old.clone());
    let shop = json!({"name": "shop", "repo": "acme/shop"});
    assert_eq!(authed(&before, Method::POST, "/v1/projects", Some(shop)).await.0, StatusCode::CREATED);
    let first = built(&before, &server_key(OLD), "main").await;
    assert!(signed_under(OLD, &first));

    let switched = router(old.clone().with_secret_keys(keys(NEW, &[(BEFORE, OLD)])));
    let server = server_key(NEW);
    assert_eq!(
        delivered(&switched, &server).await,
        first,
        "production built before the switch keeps its jobs"
    );
    let second = built(&switched, &server, "main").await;
    assert!(
        signed_under(NEW, &second) && !signed_under(OLD, &second),
        "a build since the switch, under the new key"
    );
    assert_eq!(delivered(&switched, &server).await, second, "and production's jobs go with it");
}

/// The keys the routing table an agent is sent names: the one it signs with, and every one beside it.
async fn table_keys(state: &State) -> (Value, Value) {
    let (status, table) =
        call(&router(state.clone()), Method::GET, "/v1/agent/routes", None, Some(AGENT_TOKEN)).await;
    assert_eq!(status, StatusCode::OK, "{table}");
    (table["key"].clone(), table.get("keys").cloned().unwrap_or(Value::Null))
}

#[tokio::test]
async fn routers_are_told_every_key_a_changing_control_plane_signs_grants_under_and_one_key_once_it_is_over()
{
    let public = |key: &str| keys(key, &[]).signer.public_keys()[0].clone();
    let (old, new) = (public(OLD), public(NEW));

    let accepting = state().with_secret_keys(keys(OLD, &[(NEXT, NEW)]));
    assert_eq!(table_keys(&accepting).await, (json!(old), json!([old, new])), "it signs with the old key");
    let switched = state().with_secret_keys(keys(NEW, &[(BEFORE, OLD)]));
    assert_eq!(table_keys(&switched).await, (json!(new), json!([new, old])), "and with the new one");
    let settled = state().with_secret_keys(keys(NEW, &[]));
    assert_eq!(table_keys(&settled).await, (json!(new), Value::Null), "one key, and nothing beside it");
}
