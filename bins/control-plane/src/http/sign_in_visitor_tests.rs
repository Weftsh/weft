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
    assert_eq!(kept, [("utm_source", "x")], "{visitor:?}: no word of the visitor in the sign-in itself");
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
