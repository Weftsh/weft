//! A browser's session is given no server's key (decision 0042): what `session_tests` tries on a project's variables,
//! tried on a server's install script, which holds the key that enrols it.

use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use weft_domain::TeamId;
use weft_ports::ActivityStore;

use super::router;
use super::session_tests::{cookie, send, signed_in};
use super::tests::{TOKEN, agent, call, state};

/// The attack: a script on the dashboard's page, or whoever sits at a browser left signed in, asks for the script and
/// enrols a machine of its own with the key in it, as a server the team's builds and variables are sent to.
#[tokio::test]
async fn a_browser_s_session_is_not_answered_a_server_s_install_script() {
    let state = state();
    let (login, _) = state.accounts().add_member(&TeamId::first(), "octocat").await.unwrap();
    let jar = cookie(&signed_in(&state, "octocat").await);
    let person = weft_testkit::github_account(&login);
    let own = state.accounts().issue_token(&TeamId::first(), &person).await.unwrap().token;
    let app = router(state.clone());
    let mut connected = Vec::new();
    for host in ["203.0.113.9", "203.0.113.10"] {
        let (_, made) =
            call(&app, Method::POST, "/v1/servers", Some(json!({"host": host})), Some(TOKEN)).await;
        connected.push(made["id"].as_str().unwrap().to_owned());
    }
    let (waiting, online) = (&connected[0], &connected[1]);
    assert_eq!(agent(&app, "/v1/agent/claim", json!({"server": online})).await.0, StatusCode::OK);
    let (_, listed) = call(&app, Method::GET, "/v1/servers", None, Some(TOKEN)).await;

    for (id, status) in [(waiting, "not installed"), (online, "online")] {
        let is = listed.as_array().unwrap().iter().find(|server| server["id"] == json!(id)).unwrap();
        assert_eq!(is["status"], status);
        let path = format!("/v1/servers/{id}/install-script");
        let refused = send(&app, Method::GET, &path, &[(header::COOKIE, &jar)], None).await;
        let said = String::from_utf8(refused.body).unwrap();
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{status}: {said}");
        let answer: Value = serde_json::from_str(&said).unwrap();
        assert!(answer["message"].as_str().unwrap().contains("run `weft servers install-script`"), "{said}");
        assert!(answer.get("script").is_none(), "{said}");
        assert!(!said.contains("wse1.") && !said.contains("WEFT_AGENT_TOKEN"), "{said}");

        for bearer in [own.as_str(), TOKEN] {
            let (answered, given) = call(&app, Method::GET, &path, None, Some(bearer)).await;
            assert_eq!(answered, StatusCode::OK, "a token of one's own still is: {given}");
            assert!(given["script"].as_str().unwrap().contains("WEFT_AGENT_TOKEN=wse1."), "{status}");
        }
    }

    // The same operation refused again within the minute is not written twice (decision 0190).
    let entries = state.activity.recent(&TeamId::first(), 50).await.unwrap();
    let refused: Vec<_> = entries.iter().filter(|entry| !entry.done).collect();
    assert_eq!(refused.len(), 1, "{entries:?}");
    assert_eq!(refused[0].by, "octocat");
    assert_eq!(
        refused[0].what,
        format!("servers.install_script /v1/servers/{waiting}/install-script (refused)")
    );
}
