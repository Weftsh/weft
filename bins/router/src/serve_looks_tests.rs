//! Who a project's gate lets in while another caller reads a change to the table (`specs/tla/TableLooks.tla`).

use std::sync::Arc;
use std::time::Duration;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_crypto::{Ed25519Signer, RandomTokens};
use weft_adapter_fakes::ManualClock;
use weft_contracts::ShareLink;
use weft_ports::{Signer, Tokens};

use super::super::identity_tests::{NOW, PREVIEW, PRODUCTION, data, session};
use super::{ask, rewrite, written};
use crate::RouterState;
use crate::preview::{Asked, gate};
use crate::state::tests::{once_another_has_read, waited_for, while_another_reads};

const HOME: &str = "203.0.113.9";
const TOKEN: &str = "x-weft-protection-bypass";

type Change = Box<dyn Fn(&mut Value)>;

fn at(state: &Arc<RouterState>, host: &str, header: (&str, &str)) -> StatusCode {
    waited_for(ask(state, host, "/", HOME, &[header]))
}

/// A share link for shop's previews, as a browser that took it keeps it.
fn share(signer: &Ed25519Signer) -> String {
    let link = ShareLink {
        kind: ShareLink::KIND.to_owned(),
        project: "prj_shop".to_owned(),
        issued_at: NOW,
        expires_at: NOW + 3_600_000,
        id: Some("shl_1".to_owned()),
    };
    format!("weft_share={}", link.encode(|json| signer.sign(json)))
}

/// Each table before the change lacks one thing the change adds: a person of the policy's, a member of the team, a bypass
/// token, the key a session or a share link was signed under, or sign-in itself.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lets_in_whom_a_change_another_caller_is_reading_lets_in() {
    let (signer, next, bypass) =
        (Ed25519Signer::ephemeral(), Ed25519Signer::ephemeral(), RandomTokens.issue());
    let (monalisa, link) = (session(&signer, "monalisa"), share(&signer));
    let new_key = json!(next.public_key());
    let only_the_new_key = move |table: &mut Value| {
        table["keys"] = json!([new_key]);
        table["sign_in"]["key"] = new_key.clone();
    };
    let refused = StatusCode::UNAUTHORIZED;
    let cases: [(&str, Change, (&str, &str), StatusCode); 6] = [
        (
            "person",
            Box::new(|table| table["access"][0]["allowed"] = json!(["share-links"])),
            ("cookie", &monalisa),
            StatusCode::FORBIDDEN,
        ),
        ("token", Box::new(|table| table["bypass"] = json!([])), (TOKEN, &bypass), refused),
        ("a session's key", Box::new(only_the_new_key.clone()), ("cookie", &monalisa), refused),
        ("a link's key", Box::new(only_the_new_key), ("cookie", &link), refused),
        ("sign-in", Box::new(|table| table["sign_in"] = Value::Null), ("cookie", &monalisa), refused),
        (
            "member",
            Box::new(|table| table["access"][0]["allowed"] = json!(["team-members"])),
            ("cookie", &monalisa),
            StatusCode::FORBIDDEN,
        ),
    ];
    let mut turned_away = Vec::new();
    for (added, lacks, header, refusal) in cases {
        let dir = data(&signer, &bypass).await;
        rewrite(&dir, |table| {
            table["key"] = json!(next.public_key());
            table["keys"] = json!([next.public_key(), signer.public_key()]);
            table["sign_in"]["key"] = table["key"].clone();
            let allowed = ["share-links", "bypass-tokens", "team-members", "user:monalisa"];
            table["access"] =
                json!([{"project": "prj_shop", "allowed": allowed, "protect_production": true}]);
        });
        let routes = dir.path().join("routes.json");
        let whole = std::fs::read(&routes).unwrap();
        rewrite(&dir, lacks);
        let state = Arc::new(RouterState::new(dir.path()).with_clock(ManualClock::at(NOW + 5_000)));
        assert_eq!(at(&state, PREVIEW, header), refusal, "{added}: by the table before");

        std::fs::write(&routes, &whole).unwrap();
        if added == "member" {
            rewrite(&dir, |table| {
                table["access"][0]["allowed"] = json!(["team-members"]);
                table["sign_in"]["members"] = json!(["octocat", "monalisa"]);
            });
        }
        let found = once_another_has_read(&state, || at(&state, PREVIEW, header));
        if found != StatusCode::OK {
            turned_away.push((added, found));
        }
        let stranger = while_another_reads(&state, || at(&state, PREVIEW, (TOKEN, "wbt_not_ours")));
        assert_eq!(stranger, Some(StatusCode::UNAUTHORIZED), "{added}: with no wait once it is read");
    }
    assert_eq!(turned_away, []);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn counts_once_whom_neither_table_lets_in_and_lets_in_with_no_wait_whom_the_one_before_does() {
    let (signer, bypass) = (Ed25519Signer::ephemeral(), RandomTokens.issue());
    let dir = data(&signer, &bypass).await;
    let clock = Arc::new(ManualClock::at(NOW + 5_000));
    let state = Arc::new(RouterState::new(dir.path()).with_clock(Arc::clone(&clock)));
    let (octocat, monalisa) = (session(&signer, "octocat"), session(&signer, "monalisa"));
    assert_eq!(at(&state, PRODUCTION, ("accept", "*/*")), StatusCode::OK, "production asks nobody");
    rewrite(&dir, |table| table["forwarders"] = json!(["10.0.0.9"]));
    let member = while_another_reads(&state, || at(&state, PREVIEW, ("cookie", &octocat)));
    assert_eq!(member, Some(StatusCode::OK));
    let anyone = while_another_reads(&state, || at(&state, PRODUCTION, ("accept", "*/*")));
    assert_eq!(anyone, Some(StatusCode::OK));
    let refused = once_another_has_read(&state, || at(&state, PREVIEW, ("cookie", &monalisa)));
    assert_eq!(refused, StatusCode::FORBIDDEN);
    clock.advance(Duration::from_secs(60));
    state.report_load(NOW + 65_000).unwrap();
    assert_eq!(
        written(&state, NOW),
        [
            "allowed octocat (GitHub) from 203.0.113.9 at x--shop.preview.test: 1 request",
            "refused monalisa (GitHub) from 203.0.113.9 at x--shop.preview.test: 1 request",
        ]
    );
}

/// A change that takes the project away takes its policy too, and a project with none lets in the whole team, and anyone
/// to its production: that says nothing of who may come to this one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_change_that_takes_the_project_away_lets_nobody_in() {
    let (signer, bypass) = (Ed25519Signer::ephemeral(), RandomTokens.issue());
    let dir = data(&signer, &bypass).await;
    let closed = json!([{"project": "prj_shop", "allowed": ["user:monalisa"], "protect_production": true}]);
    rewrite(&dir, |table| table["access"] = closed);
    let state = Arc::new(RouterState::new(dir.path()).with_clock(ManualClock::at(NOW + 5_000)));
    let octocat = session(&signer, "octocat");
    for (host, refusal) in [(PREVIEW, StatusCode::FORBIDDEN), (PRODUCTION, StatusCode::UNAUTHORIZED)] {
        let before = std::fs::read(dir.path().join("routes.json")).unwrap();
        assert_eq!(at(&state, host, ("cookie", &octocat)), refusal);
        rewrite(&dir, |table| {
            table["routes"] = json!([]);
            table["access"] = json!([]);
        });
        let gone = once_another_has_read(&state, || at(&state, host, ("cookie", &octocat)));
        assert_eq!(gone, refusal, "{host}");
        std::fs::write(dir.path().join("routes.json"), before).unwrap();
    }
}

/// The project may be gone from the table by the time a request matched to it comes to the gate.
#[tokio::test]
async fn judges_nobody_by_a_table_that_no_longer_has_the_project() {
    let dir = data(&Ed25519Signer::ephemeral(), "wbt_any").await;
    let state = RouterState::new(dir.path());
    let route = state.match_route(PRODUCTION, false).unwrap().0;
    let (uri, headers) = ("/".parse().unwrap(), axum::http::HeaderMap::new());
    let judged = |this_server| {
        let asked = Asked { method: &Method::GET, uri: &uri, headers: &headers, this_server, internal: None };
        gate(&state, &route, &asked, None).map(|_| ()).map_err(|refused| refused.status())
    };
    assert_eq!(judged(false), Ok(()), "production asks nobody");
    rewrite(&dir, |table| table["routes"] = json!([]));
    assert_eq!(judged(false), Err(StatusCode::SERVICE_UNAVAILABLE));
    assert_eq!(judged(true), Ok(()), "a cron of its own, which no policy decides");
}
