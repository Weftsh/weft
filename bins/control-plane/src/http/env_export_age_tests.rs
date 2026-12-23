//! An encrypted export is mailed only to an address confirmed as long ago as a browser's session lasts (decision
//! 0200): these ask for one sooner, as everybody who may ask, and read what is refused, mailed and counted.

use std::time::Duration;

use axum::Router;
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use weft_adapter_fakes::MemoryMailer;
use weft_domain::{SESSION_LENGTH, TeamId};

use super::env_security_tests::{confirm_alert, mailing_shop, member_of, plaintext_in};
use super::session_tests::{cookie, send, signed_in};
use super::tests::{TOKEN, call};

const EXPORT: &str = "/v1/projects/shop/env/export";
const HOUR: Duration = Duration::from_secs(60 * 60);
const MILLISECOND: Duration = Duration::from_millis(1);

async fn export(app: &Router, token: &str) -> (StatusCode, Value) {
    call(app, Method::POST, EXPORT, Some(json!({"environment": "production"})), Some(token)).await
}

/// Who was mailed an export, in order.
fn mailed(mailer: &MemoryMailer) -> Vec<String> {
    let exports = mailer.sent().into_iter().filter(|mail| mail.text.contains("BEGIN WEFT ENV ENC"));
    exports.map(|mail| mail.to.to_string()).collect()
}

/// Refused for an address too new: with the words that say so, and no key.
fn refused_as_too_new((status, body): (StatusCode, Value), address: &str, when: &str) {
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let message = body["message"].as_str().unwrap();
    assert!(message.contains(&format!("{address} can be used {when}")), "{message}");
    assert!(message.contains("confirmed at least 12 hours ago"), "{message}");
    assert!(message.contains("`weft env pull shop --environment production`"), "{message}");
    assert!(body.get("key").is_none() && !plaintext_in(&body), "{body}");
}

#[tokio::test]
async fn an_export_waits_until_its_address_was_confirmed_a_session_s_length_ago() {
    let (app, state, mailer, clock) = mailing_shop().await;
    confirm_alert(&app, &state, &mailer, "ops@example.com").await;
    refused_as_too_new(export(&app, TOKEN).await, "o***@example.com", "in 12 hours");
    clock.advance(11 * HOUR);
    refused_as_too_new(export(&app, TOKEN).await, "o***@example.com", "in 1 hour");
    clock.advance(HOUR - MILLISECOND);
    refused_as_too_new(export(&app, TOKEN).await, "o***@example.com", "in a minute");
    assert_eq!(mailed(&mailer), [""; 0]);
    clock.advance(MILLISECOND);
    let (status, exported) = export(&app, TOKEN).await;
    assert_eq!(status, StatusCode::OK, "at exactly 12 hours: {exported}");
    clock.advance(HOUR);
    assert_eq!(export(&app, TOKEN).await.0, StatusCode::OK, "and after it");
    assert_eq!(mailed(&mailer), ["ops@example.com"; 2]);
}

/// The list is in the order the addresses were named, not confirmed, so a newer one can stand first.
#[tokio::test]
async fn of_several_addresses_the_first_old_enough_is_mailed_and_a_refusal_names_the_next_to_be() {
    let (app, state, mailer, clock) = mailing_shop().await;
    let late = json!({"address": "late@example.com"});
    assert_eq!(call(&app, Method::POST, "/v1/alerts", Some(late), Some(TOKEN)).await.0, StatusCode::CREATED);
    clock.advance(HOUR);
    confirm_alert(&app, &state, &mailer, "early@example.com").await;
    clock.advance(HOUR);
    confirm_alert(&app, &state, &mailer, "late@example.com").await;
    let (_, listed) = call(&app, Method::GET, "/v1/alerts", None, Some(TOKEN)).await;
    assert_eq!(listed[0]["address"], "late@example.com", "the newer stands before the older: {listed}");

    clock.advance(HOUR);
    refused_as_too_new(export(&app, TOKEN).await, "e***@example.com", "in 10 hours");
    clock.advance(10 * HOUR);
    assert_eq!(export(&app, TOKEN).await.0, StatusCode::OK);
    clock.advance(HOUR);
    assert_eq!(export(&app, TOKEN).await.0, StatusCode::OK);
    assert_eq!(
        mailed(&mailer),
        ["early@example.com", "late@example.com"],
        "the first in the list that may be"
    );
}

#[tokio::test]
async fn an_address_removed_and_named_again_counts_from_its_new_confirmation() {
    let (app, state, mailer, clock) = mailing_shop().await;
    confirm_alert(&app, &state, &mailer, "ops@example.com").await;
    clock.advance(SESSION_LENGTH);
    let gone = call(&app, Method::DELETE, "/v1/alerts/ops@example.com", None, Some(TOKEN)).await;
    assert!(gone.0.is_success(), "{gone:?}");
    let (status, none) = export(&app, TOKEN).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(none["message"].as_str().unwrap().starts_with("add and confirm a team alert address first"));
    confirm_alert(&app, &state, &mailer, "ops@example.com").await;
    refused_as_too_new(export(&app, TOKEN).await, "o***@example.com", "in 12 hours");
    clock.advance(SESSION_LENGTH);
    assert_eq!(export(&app, TOKEN).await.0, StatusCode::OK);
}

/// Whoever took a session could name an address of their own with it, confirm it and have the variables mailed there.
/// A token of any kind is held to the same, so there is no way round by making one.
#[tokio::test]
async fn everybody_who_may_export_waits_for_the_address_alike() {
    let (app, state, mailer, clock) = mailing_shop().await;
    let member = member_of(&state, TeamId::first().as_str(), "octocat").await;
    let scoped = json!({"name": "claude", "project": "shop", "reach": "production"});
    let (_, made) = call(&app, Method::POST, "/v1/tokens", Some(scoped), Some(TOKEN)).await;
    let agent = made["token"].as_str().unwrap().to_owned();
    confirm_alert(&app, &state, &mailer, "ops@example.com").await;

    let asked = || Some(json!({"environment": "production"}));
    clock.advance(11 * HOUR);
    let jar = cookie(&signed_in(&state, "octocat").await);
    let headers = [(header::COOKIE, jar.as_str()), (header::ORIGIN, "http://cp.weft.test")];
    for token in [TOKEN, &member, &agent] {
        refused_as_too_new(export(&app, token).await, "o***@example.com", "in 1 hour");
    }
    let by_session = send(&app, Method::POST, EXPORT, &headers, asked()).await;
    let answer = serde_json::from_slice(&by_session.body).unwrap();
    refused_as_too_new((by_session.status, answer), "o***@example.com", "in 1 hour");
    assert_eq!(mailed(&mailer), [""; 0]);

    clock.advance(HOUR);
    for token in [TOKEN, &member, &agent] {
        assert_eq!(export(&app, token).await.0, StatusCode::OK);
    }
    assert_eq!(send(&app, Method::POST, EXPORT, &headers, asked()).await.status, StatusCode::OK);
    assert_eq!(mailed(&mailer).len(), 4);
}

/// The clock stands still through the minute the exports are counted in, so a refusal that cost one would show.
#[tokio::test]
async fn an_export_refused_for_a_new_address_costs_the_team_nothing() {
    let (app, state, mailer, clock) = mailing_shop().await;
    confirm_alert(&app, &state, &mailer, "ops@example.com").await;
    clock.advance(SESSION_LENGTH - MILLISECOND);
    for _ in 0..25 {
        refused_as_too_new(export(&app, TOKEN).await, "o***@example.com", "in a minute");
    }
    clock.advance(MILLISECOND);
    for n in 0..20 {
        assert_eq!(export(&app, TOKEN).await.0, StatusCode::OK, "export {n}");
    }
    assert_eq!(export(&app, TOKEN).await.0, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(mailed(&mailer).len(), 20);
}
