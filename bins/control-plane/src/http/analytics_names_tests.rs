//! What product analytics is told of a person's own team, which is named after their login: never that name, in no
//! event's id and in no property (decision 0028).

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU16, Ordering};
use std::time::Duration;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use serde_json::json;
use tower::ServiceExt;
use weft_adapter_fakes::{FakeStripe, ManualClock, PLAN_PRICE, RecordingAnalytics};
use weft_domain::{BuildEnd, Found, GitHubAccount, GitHubLogin, RevisionId, TeamBilling, TeamId};
use weft_ports::{BillingStore, UptimeProbe};

use super::billing::tests::{SECRET, told};
use super::reused_login_tests::{signing_in, signs_in_from};
use super::router;
use super::tests::{State, call};
use crate::uptime::check_every_production;

/// Answers every check with the one status it holds; holding `NO_ANSWER`, it fails as a check does that meets another
/// name's certificate, whose words name the address asked.
struct Answering(AtomicU16);

const NO_ANSWER: u16 = 0;

impl UptimeProbe for Answering {
    async fn check(&self, url: &str) -> Found {
        match self.0.load(Ordering::Relaxed) {
            NO_ANSWER => Found::Failed {
                why: format!(
                    "could not connect: invalid peer certificate: certificate not valid for name \"{url}\"; \
                     certificate is only valid for DnsName(\"other.example\")"
                ),
                took_ms: 7,
            },
            status => Found::Answered { status, took_ms: 7 },
        }
    }
}

/// Someone new signs in by `referrer`'s link, from a visit to the site.
async fn referred(
    state: &State,
    github: &weft_adapter_fakes::FakeGitHub,
    referrer: &str,
    new: (u64, &str),
) -> String {
    let referrer = GitHubLogin::parse(referrer).unwrap();
    let code = state.referrals().ensure_code(&referrer).await.unwrap().code;
    let link = format!("/v1/auth/github?ref={code}&visitor=019b5400-7c1a-7d3e-9f42-5b8e0c6a1d27");
    signs_in_from(state, github, new, &link).await.0
}

/// Alice's team pays for the first time, which credits whoever referred it.
async fn pays(state: &State, team: &TeamId) {
    let mut billing = TeamBilling::new(team.clone());
    billing.customer = Some("cus_1".to_owned());
    let lock = state.billing.lock_billing(team).await.unwrap();
    state.billing.save_billing(&lock, &billing).await.unwrap();
    state.billing.unlock_billing(lock).await;
    let invoice =
        json!({"id": "in_1", "object": "invoice", "customer": "cus_1", "amount_paid": 500, "status": "paid"});
    let event = json!({"id": "evt_1", "type": "invoice.paid", "data": {"object": invoice}});
    told(state, &router(state.clone()), &event.to_string()).await;
}

/// Her production goes live, down for three minutes, up again, and down once more with no answer: its project's id.
async fn goes_down_and_up(state: &State, clock: &ManualClock, team: &TeamId, token: &str) -> String {
    let app = router(state.clone());
    let site = json!({"name": "alice-site", "repo": "alice/site"});
    let (status, made) = call(&app, Method::POST, "/v1/projects", Some(site), Some(token)).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    let deploy = "/v1/projects/alice-site/deployments";
    let (status, started) = call(&app, Method::POST, deploy, None, Some(token)).await;
    assert!(status.is_success(), "{started}");
    let project = state.projects().get(team, "alice-site").await.unwrap().id;
    let revision = RevisionId::parse(started["id"].as_str().unwrap()).unwrap();
    state.deployments().finish(&project, &revision, BuildEnd::Ready, Vec::new(), None, None).await.unwrap();
    let probe = Arc::new(Answering(AtomicU16::new(200)));
    for status in [200, 502, 502, 502, 200, NO_ANSWER, NO_ANSWER] {
        probe.0.store(status, Ordering::Relaxed);
        check_every_production(state, &probe).await;
        clock.advance(Duration::from_secs(60));
    }
    project.to_string()
}

async fn sends_feedback(state: &State, session: &str) {
    let feedback = json!({"category": "idea", "message": "Add dark mode", "page": "/servers/"});
    let request = Request::post("/v1/feedback")
        .header(header::HOST, "cp.weft.test")
        .header(header::ORIGIN, state.public_url.as_str())
        .header("sec-fetch-site", "same-origin")
        .header(header::COOKIE, session)
        .body(Body::from(feedback.to_string()))
        .unwrap();
    assert_eq!(router(state.clone()).oneshot(request).await.unwrap().status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn nothing_it_is_told_of_a_persons_own_team_holds_their_login() {
    let (state, github) = signing_in(true);
    let heard = RecordingAnalytics::default();
    let clock = Arc::new(ManualClock::at(1_000));
    let stripe = Arc::new(FakeStripe::default());
    let mut state = state.with_analytics(heard.clone()).with_stripe(stripe, SECRET, PLAN_PRICE);
    state.clock = clock.clone();
    let alice = GitHubLogin::parse("alice").unwrap();
    let team = TeamId::own(&alice);
    assert_eq!(team.as_str(), "team_gh_alice");

    let session = referred(&state, &github, "bob", (1, "alice")).await;
    referred(&state, &github, "alice", (2, "carol")).await;
    pays(&state, &team).await;
    let token = state.accounts().issue_token(&team, &GitHubAccount::new(1, alice)).await.unwrap().token;
    let copied = "/v1/referrals/copied";
    let app = router(state.clone());
    assert_eq!(call(&app, Method::POST, copied, Some(json!({})), Some(&token)).await.0, StatusCode::OK);
    sends_feedback(&state, &session).await;
    let project = goes_down_and_up(&state, &clock, &team, &token).await;

    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
    let events = heard.captured();
    let sent: BTreeSet<&str> = events.iter().map(|event| event.event.as_str()).collect();
    for name in [
        "$identify",
        "signed_in",
        "referred_signup_attributed",
        "referral_credit_awarded",
        "referral_link_copied",
        "weft_feedback_submitted",
        "production_down",
        "production_up",
        "projects.create",
    ] {
        assert!(sent.contains(name), "{name} was not sent: {sent:?}");
    }
    let property = |event: &str, property: &str| {
        let sent = events.iter().find(|sent| sent.event == event).unwrap();
        (sent.distinct_id.clone(), sent.properties.get(property).map(|sent| sent.as_str().to_owned()))
    };
    let known_by =
        |login: &str| state.analytics_id(&TeamId::own(&GitHubLogin::parse(login).unwrap())).to_string();
    let (alices, bobs) = (known_by("alice"), known_by("bob"));
    assert_eq!(property("referred_signup_attributed", "referred_team"), (bobs.clone(), Some(alices.clone())));
    assert_eq!(property("referral_credit_awarded", "referred_team"), (bobs, Some(alices.clone())));
    assert_eq!(property("referral_link_copied", "by"), (alices.clone(), Some("member".to_owned())));
    assert_eq!(property("production_down", "project"), (alices.clone(), Some(project.clone())));
    assert_eq!(property("production_up", "project"), (alices, Some(project)));
    let downs = events.iter().filter(|sent| sent.event == "production_down");
    let reasons: Vec<_> = downs.map(|down| down.properties["reason"].as_str()).collect();
    assert_eq!(reasons, ["502", "no_answer"]);
    let telling: Vec<_> = events.iter().filter(|event| format!("{event:?}").contains("alice")).collect();
    assert!(telling.is_empty(), "{telling:#?}");
}
