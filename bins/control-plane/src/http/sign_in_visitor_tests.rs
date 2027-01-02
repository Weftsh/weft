//! The visits to weft.sh before a sign-in join the team's events only by an id PostHog itself makes (decision 0028).

use super::super::reused_login_tests::{signing_in, signs_in_from};
use weft_adapter_fakes::RecordingAnalytics;

/// What a visitor's PostHog calls them: a UUID.
const VISITOR: &str = "019b5400-7c1a-7d3e-9f42-5b8e0c6a1d27";

/// Signs somebody new in by a link with `visitor`: the ids their visits are joined by, each under the id of the
/// sign-in itself.
async fn joined_by(visitor: &str) -> Vec<String> {
    let (state, github) = signing_in(true);
    let heard = RecordingAnalytics::default();
    let state = state.with_analytics(heard.clone());
    let link = format!("/v1/auth/github?utm_source=x&visitor={visitor}");
    let (_, landed) = signs_in_from(&state, &github, (1, "octocat"), &link).await;
    assert_eq!(landed, "/", "{visitor:?}: the sign-in goes on");
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
    let events = heard.captured();
    let signed = events.iter().find(|sent| sent.event == "signed_in").expect("signed_in");
    let kept: Vec<_> = signed.properties.iter().map(|(key, value)| (key.as_str(), value.as_str())).collect();
    // The attribution the link carried, and every event's own tags (issue 2573) — and no word of the visitor.
    let release = weft_contracts::release();
    assert_eq!(
        kept,
        [
            ("app", "weft"),
            ("environment", "production"),
            ("product", "weft"),
            ("release", release.as_str()),
            ("utm_source", "x"),
        ],
        "{visitor:?}: no word of the visitor in the sign-in itself"
    );
    let joins = events.iter().filter(|sent| sent.event == "$identify");
    joins
        .map(|join| {
            assert_eq!(join.distinct_id, signed.distinct_id, "{visitor:?}");
            join.properties["$anon_distinct_id"].as_str().to_owned()
        })
        .collect()
}

#[tokio::test]
async fn joins_the_visits_of_a_uuid_and_of_nothing_else() {
    assert_eq!(joined_by(VISITOR).await, [VISITOR]);
    let long = "a".repeat(200);
    let cut_long = format!("{VISITOR}{long}");
    let accented = "%C3%A9".repeat(18);
    let elsewhere = VISITOR.replace("-7d3e-", "7-d3e-");
    let undashed = VISITOR.replace('-', "0");
    for other in ["anon-1", "", &long, &cut_long, &accented, &elsewhere, &undashed] {
        assert_eq!(joined_by(other).await, Vec::<String>::new(), "{other:?}");
    }
}

/// A new account is counted once, as `user_signed_up`, at the sign-in that makes its first team — and
/// never again, though `signed_in` counts every sign-in (issue 2573).
#[tokio::test]
async fn counts_a_sign_up_once_at_the_sign_in_that_makes_a_first_team() {
    let (state, github) = signing_in(true);
    let heard = RecordingAnalytics::default();
    let state = state.with_analytics(heard.clone());
    signs_in_from(&state, &github, (1, "octocat"), "/v1/auth/github").await;
    signs_in_from(&state, &github, (1, "octocat"), "/v1/auth/github").await;
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
    let events = heard.captured();
    let signed_up: Vec<_> = events.iter().filter(|sent| sent.event == "user_signed_up").collect();
    assert_eq!(signed_up.len(), 1, "one sign-up for two sign-ins: {events:?}");
    assert_eq!(events.iter().filter(|sent| sent.event == "signed_in").count(), 2);
    assert_eq!(signed_up[0].properties["product"], "weft");
    assert_eq!(signed_up[0].properties["app"], "weft");
    // The sign-up is the new team's, under the same id as its other events.
    let signed = events.iter().find(|sent| sent.event == "signed_in").expect("signed_in");
    assert_eq!(signed_up[0].distinct_id, signed.distinct_id);
}
