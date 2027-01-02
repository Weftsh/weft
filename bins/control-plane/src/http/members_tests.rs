use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_domain::TeamId;

use crate::http::router;
use crate::http::team_tests::member_of;
use crate::http::tests::{TOKEN, call, state};

/// Whoami hands the dashboard the team's analytics id (issue 2573): the very id the team's events go under,
/// made of a number alone, so the dashboard can identify itself there without naming anybody.
#[tokio::test]
async fn whoami_says_the_teams_analytics_id() {
    let state = state();
    let expected = state.analytics_id(&TeamId::first()).to_string();
    let app = router(state.clone());
    let member = member_of(&state, TeamId::first().as_str(), "octocat").await;
    for token in [TOKEN, &member] {
        let (status, me) = call(&app, Method::GET, "/v1/me", None, Some(token)).await;
        assert_eq!(status, StatusCode::OK, "{me}");
        assert_eq!(me["analytics_id"], expected, "{me}");
    }
}

/// What the dashboard says a new project will answer under: this control plane's own domain, never the hosted Weft's.
#[tokio::test]
async fn whoami_says_the_domain_apps_answer_under_to_whoever_is_signed_in_and_to_nobody_else() {
    let mut state = state();
    state.domains = weft_contracts::Domains {
        platform: "apps.example.com".into(),
        previews: "previews.example.com".into(),
    };
    let app = router(state.clone());
    let member = member_of(&state, TeamId::first().as_str(), "octocat").await;
    let shop = json!({"name": "shop", "repo": "acme/shop"});
    assert_eq!(
        call(&app, Method::POST, "/v1/projects", Some(shop), Some(TOKEN)).await.0,
        StatusCode::CREATED
    );
    let ci = json!({"name": "ci", "project": "shop"});
    let (status, made) = call(&app, Method::POST, "/v1/tokens", Some(ci), Some(TOKEN)).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    let agent = made["token"].as_str().unwrap();

    for (who, token) in [("the operator", TOKEN), ("a member", &member), ("an agent", agent)] {
        let (status, me) = call(&app, Method::GET, "/v1/me", None, Some(token)).await;
        assert_eq!(status, StatusCode::OK, "{who}: {me}");
        assert_eq!(me["apps_domain"], "apps.example.com", "{who}: {me}");
        let asked = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": "whoami", "arguments": {}}});
        let (_, said) = call(&app, Method::POST, "/v1/mcp", Some(asked), Some(token)).await;
        let text = said["result"]["content"][0]["text"].as_str().unwrap_or_default();
        let told: Value = serde_json::from_str(text).unwrap_or_default();
        assert_eq!(told["apps_domain"], "apps.example.com", "{who}, over MCP: {said}");
    }
    for token in [None, Some("no-token-of-anyones")] {
        let (status, refused) = call(&app, Method::GET, "/v1/me", None, token).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{refused}");
        assert!(!refused.to_string().contains("example.com"), "{refused}");
    }
}
