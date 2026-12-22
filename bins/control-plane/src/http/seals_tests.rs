//! `POST /v1/agent/seals` (decision 0227), as a server that holds the team's bucket's key would try it to have a
//! build of its own run on the team's other servers.

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_crypto::{Ed25519Check, sha256_hex};
use weft_application::ServerKeys;
use weft_contracts::seals::Seal;
use weft_domain::kept::{Contents, KeptObject};
use weft_domain::{ServerId, TeamId};
use weft_ports::SignatureCheck;

use super::super::router;
use super::super::secret_key_tests::{NEW, OLD, keys, server_key};
use super::super::tests::{State, authed, call, state};
use crate::secret_keys::BEFORE;

fn key_for(state: &State, team: &str, server: &str) -> String {
    let keys = ServerKeys { auth: state.server_keys.as_ref() };
    keys.issue(&TeamId::parse(team).unwrap(), &ServerId::parse(server).unwrap())
}

/// `shop` live on `srv_1`, which built it: the app, its state, its revision and the job that built it.
async fn live() -> (Router, State, String, String) {
    let state = state();
    let app = router(state.clone());
    let shop = json!({"name": "shop", "repo": "acme/shop"});
    authed(&app, Method::POST, "/v1/projects", Some(shop)).await;
    let (_, started) = authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    let key = key_for(&state, "team_default", "srv_1");
    let (_, claimed) =
        call(&app, Method::POST, "/v1/agent/claim", Some(json!({"server": "srv_1"})), Some(&key)).await;
    let job = claimed["job"]["id"].as_str().unwrap().to_owned();
    let done = Some(json!({"server": "srv_1", "succeeded": true}));
    call(&app, Method::POST, &format!("/v1/agent/jobs/{job}/report"), done, Some(&key)).await;
    (app, state, started["id"].as_str().unwrap().to_owned(), job)
}

/// `server`, with `key`, asks for a seal of `object` as holding `build`, naming `job`.
async fn asks(
    app: &Router,
    (key, server): (&str, &str),
    object: &str,
    job: Option<&str>,
) -> (StatusCode, Value) {
    let body =
        json!({"server": server, "job": job, "object": object, "sha256": sha256_hex(b"build"), "bytes": 5});
    call(app, Method::POST, "/v1/agent/seals", Some(body), Some(key)).await
}

#[tokio::test]
async fn seals_for_the_server_an_app_runs_on_and_for_no_other() {
    let (app, state, revision, job) = live().await;
    let (_, project) = authed(&app, Method::GET, "/v1/projects/shop", None).await;
    let project = project["id"].as_str().unwrap();
    let build = format!("images/{project}/{revision}.tar.gz");
    let own = key_for(&state, "team_default", "srv_1");
    let (_, storage) = call(&app, Method::GET, "/v1/agent/storage", None, Some(&own)).await;
    let trusted = storage["keys"][0].as_str().unwrap().to_owned();
    for object in [
        build.clone(),
        format!("cache/{project}/production.tar.gz"),
        format!("isr/{project}/{revision}/manifest.json"),
        format!("image-cache/{project}/{revision}/manifest.json"),
    ] {
        let (status, answer) = asks(&app, (&own, "srv_1"), &object, Some(&job)).await;
        assert_eq!(status, StatusCode::OK, "{object}: {answer}");
        let seal: Seal = serde_json::from_value(answer).unwrap();
        let verify = |message: &[u8], signature: &[u8]| Ed25519Check.verify(&trusted, message, signature);
        let kept = KeptObject::at(&object).unwrap();
        assert!(seal.seals(&kept, &Contents::new(&sha256_hex(b"build"), 5).unwrap(), verify), "{object}");
        assert!(!seal.seals(&kept, &Contents::new(&sha256_hex(b"evil!"), 5).unwrap(), verify), "{object}");
    }

    let (another, theirs) = (key_for(&state, "team_default", "srv_2"), key_for(&state, "team_x", "srv_9"));
    for (who, server, object, job) in [
        (&another, "srv_2", build.clone(), None),
        (&another, "srv_2", build.clone(), Some(job.as_str())),
        (&another, "srv_1", build.clone(), Some(job.as_str())),
        (&another, "srv_2", format!("cache/{project}/production.tar.gz"), None),
        (&another, "srv_2", format!("isr/{project}/{revision}/manifest.json"), None),
        (&theirs, "srv_9", build.clone(), Some(job.as_str())),
        (&own, "srv_1", format!("cache/{project}/previews.tar.gz"), None),
        (&own, "srv_1", format!("cache/{project}/previews.tar.gz"), Some(job.as_str())),
        (&own, "srv_1", format!("images/{project}/rev_none.tar.gz"), Some(job.as_str())),
        (&own, "srv_1", format!("images/prj_none/{revision}.tar.gz"), Some(job.as_str())),
    ] {
        let (status, answer) = asks(&app, (who, server), &object, job).await;
        assert_eq!((status, &answer["code"]), (StatusCode::FORBIDDEN, &json!("forbidden")), "{object}");
        assert_eq!(answer.get("seal"), None);
    }
    // Another team's project and one there is not are refused in the same words.
    let said = async |object: &str| {
        let message = asks(&app, (&theirs, "srv_9"), object, None).await.1["message"].to_string();
        message.replace(object, "it")
    };
    assert_eq!(said(&build).await, said("images/prj_none/rev_none.tar.gz").await);
}

#[tokio::test]
async fn seals_nothing_but_what_a_server_keeps_to_run_or_build_from_again() {
    let (app, state, revision, _) = live().await;
    let own = key_for(&state, "team_default", "srv_1");
    for object in ["blobs/prj_1/file", "isr/prj_1/rev_1/app/page.js", "../images/prj_1/rev_1.tar.gz", ""] {
        let (status, answer) = asks(&app, (&own, "srv_1"), object, None).await;
        assert_eq!((status, &answer["code"]), (StatusCode::BAD_REQUEST, &json!("invalid_input")), "{object}");
    }
    let object = format!("images/prj_1/{revision}.tar.gz");
    let digest = |sha256: &str| json!({"server": "srv_1", "object": object, "sha256": sha256, "bytes": 5});
    for sha256 in ["", "abc", &sha256_hex(b"build").to_uppercase(), &format!("{}\n", "a".repeat(64))] {
        let asked = call(&app, Method::POST, "/v1/agent/seals", Some(digest(sha256)), Some(&own)).await;
        assert_eq!(asked.0, StatusCode::BAD_REQUEST, "{sha256}");
    }
}

/// What was sealed before a change of the secret key is taken back until the change ends (decision 0176).
#[tokio::test]
async fn names_both_keys_while_the_secret_key_changes() {
    let named = async |held: crate::secret_keys::SecretKeys| {
        let app = router(state().with_secret_keys(held));
        let key = server_key(OLD);
        call(&app, Method::GET, "/v1/agent/storage", None, Some(&key)).await.1["keys"].clone()
    };
    let before = named(keys(OLD, &[])).await;
    let during = named(keys(NEW, &[(BEFORE, OLD)])).await;
    assert_eq!((before.as_array().unwrap().len(), during.as_array().unwrap().len()), (1, 2));
    assert_eq!(during[1], before[0], "the one before still counts, after the one it seals with");
}
