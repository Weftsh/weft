//! Every answer to a browser's session names the team it was made for (decision 0259), as `Answer` of
//! `specs/tla/KeptAnswers.tla` has it: in `KeptAnswersMC.must-fail-guessed.cfg` none does, and one that was on its way
//! while its member was moved passes for the other team's. Nobody else is told a team.

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::Router;
use axum::http::{HeaderMap, HeaderName, Method, StatusCode, header};
use serde_json::{Value, json};
use weft_adapter_crypto::XChaChaSealer;
use weft_contracts::{IDEMPOTENCY_KEY_HEADER, OPERATIONS, REPLAYED_HEADER, TEAM_HEADER, uploads};
use weft_domain::{RateLimit, TeamId};
use weft_testkit::block_on;

use super::super::oauth::tests as oauth_tests;
use super::super::open_bodies_tests::paths;
use super::super::router;
use super::super::session_tests::{Sent, cookie, send, signed_in};
use super::super::team_tests::member_of;
use super::super::tests::{State, TOKEN, method, state};
use super::table::{Line, Who, table};
use super::world::world;
use crate::api_limits::ApiLimits;

const HERE: &str = "http://cp.weft.test";
const FIRST: &str = "team_default";
const OTHER: &str = "team_other";

/// The teams `headers` name: none, or the one.
fn named(headers: &HeaderMap) -> Vec<&str> {
    headers.get_all(TEAM_HEADER).iter().map(|team| team.to_str().unwrap()).collect()
}

/// Every row of `callers.txt` asked as each of `whom`: how each was answered, and the teams its answer named.
async fn walked(whom: &[Who]) -> Vec<(&'static str, Who, StatusCode, Vec<String>)> {
    let (world, mut answers) = (world().await, Vec::new());
    for line in &table() {
        let row = match line {
            Line::Row(row) => row,
            Line::Meanwhile(happens) => {
                world.meanwhile(happens).await;
                continue;
            }
        };
        for who in whom {
            let sent = world.sent(*who, row.op, &world.filled(*who, &row.says)).await;
            let teams = named(&sent.headers).into_iter().map(str::to_owned).collect();
            answers.push((row.op.id, *who, sent.status, teams));
        }
    }
    answers
}

#[tokio::test]
async fn every_operation_tells_a_member_s_browser_which_team_it_answered_for() {
    let answers = walked(&[Who::MembersBrowser]).await;
    let unnamed: Vec<_> = answers.iter().filter(|(_, _, _, teams)| *teams != [FIRST]).collect();
    assert!(unnamed.is_empty(), "{unnamed:#?}");
    let asked: BTreeSet<&str> = answers.iter().map(|(id, ..)| *id).collect();
    assert_eq!(
        asked,
        OPERATIONS.iter().map(|op| op.id).collect(),
        "each operation has its row in callers.txt"
    );
    let statuses: BTreeSet<u16> = answers.iter().map(|(_, _, status, _)| status.as_u16()).collect();
    assert!(statuses.is_superset(&[200, 201, 400, 403, 404, 409].into()), "refusals too: {statuses:?}");
}

/// A bearer token of any kind, no credential at all, and the browser of somebody taken off their only team.
#[tokio::test]
async fn no_operation_tells_anybody_else_a_team() {
    let others: Vec<Who> = Who::ALL.into_iter().filter(|who| *who != Who::MembersBrowser).collect();
    let told: Vec<_> = walked(&others).await.into_iter().filter(|(.., teams)| !teams.is_empty()).collect();
    assert!(told.is_empty(), "{told:#?}");
}

/// A control plane, with `ann` of the first team signed in: its state, and her cookie.
async fn with_ann() -> (State, String) {
    let state = state();
    state.accounts().add_member(&TeamId::first(), "ann").await.unwrap();
    let jar = cookie(&signed_in(&state, "ann").await);
    (state, jar)
}

/// What `jar`'s browser is answered from this control plane's own page, sending `more` besides.
async fn asks(
    app: &Router,
    jar: &str,
    method: Method,
    path: &str,
    more: &[(&'static str, &str)],
    body: Option<Value>,
) -> Sent {
    let mut headers = vec![(header::COOKIE, jar), (header::ORIGIN, HERE)];
    headers.extend(more.iter().map(|(name, value)| (HeaderName::from_static(name), *value)));
    send(app, method, path, &headers, body).await
}

fn team_said(sent: &Sent) -> Value {
    serde_json::from_slice::<Value>(&sent.body).unwrap()["team"].clone()
}

#[tokio::test]
async fn an_answer_that_was_on_its_way_while_its_member_was_moved_names_the_team_it_was_made_for() {
    let (state, jar) = with_ann().await;
    state.accounts().add_member(&TeamId::parse(OTHER).unwrap(), "ann").await.unwrap();
    let app = router(state.clone());
    let me = asks(&app, &jar, Method::GET, "/v1/me", &[], None).await;
    assert_eq!((named(&me.headers), team_said(&me)), (vec![FIRST], json!(FIRST)));

    let accounts = state.clone();
    state.servers.after_the_next_look(move |_| {
        let (_, removed) = block_on(accounts.accounts().remove_member(&TeamId::first(), "ann")).unwrap();
        assert!(removed);
    });
    let late = asks(&app, &jar, Method::GET, "/v1/servers", &[], None).await;
    assert_eq!((late.status, named(&late.headers)), (StatusCode::OK, vec![FIRST]));

    // Had she not been moved during that read, this would be the first team's still.
    let next = asks(&app, &jar, Method::GET, "/v1/servers", &[], None).await;
    assert_eq!((next.status, named(&next.headers)), (StatusCode::OK, vec![OTHER]));
    let me = asks(&app, &jar, Method::GET, "/v1/me", &[], None).await;
    assert_eq!((named(&me.headers), team_said(&me)), (vec![OTHER], json!(OTHER)));
}

/// The world's variables are sealed under a key this control plane no longer has, and a caller is answered once a minute.
#[tokio::test]
async fn a_failure_and_a_caller_told_to_wait_name_the_team_too() {
    let mut world = world().await;
    world.state.sealer = Arc::new(XChaChaSealer::ephemeral());
    let once = Some(RateLimit::new(1, 60).unwrap());
    world.state.abuse.api = ApiLimits { caller: once, team: None, app: None, server: None };
    world.app = router(world.state.clone());
    let copies = OPERATIONS.iter().find(|op| op.id == "env.copy_from").unwrap();
    let says = json!({"name": "acme-shop", "from": "acme-blog", "environment": "preview", "overwrite": true});
    for status in [StatusCode::INTERNAL_SERVER_ERROR, StatusCode::TOO_MANY_REQUESTS] {
        let sent = world.sent(Who::MembersBrowser, copies, says.as_object().unwrap()).await;
        assert_eq!((sent.status, named(&sent.headers)), (status, vec![FIRST]));
    }
}

#[tokio::test]
async fn a_browser_that_is_signed_out_or_on_no_team_is_told_none() {
    let (state, ended) = with_ann().await;
    state.accounts().sign_out(ended.split_once('=').unwrap().1).await.unwrap();
    let stranger = cookie(&signed_in(&state, "stranger").await);
    let app = router(state);
    for (jar, status) in [(&ended, StatusCode::UNAUTHORIZED), (&stranger, StatusCode::FORBIDDEN)] {
        for path in ["/v1/me", "/v1/projects"] {
            let sent = asks(&app, jar, Method::GET, path, &[], None).await;
            assert_eq!((sent.status, named(&sent.headers)), (status, vec![]), "{path}");
        }
    }
}

/// An answer is kept for a key without the team it named, and a member's keys are theirs by token and browser alike.
#[tokio::test]
async fn an_answer_given_again_names_the_team_of_the_call_it_is_given_to() {
    let (state, jar) = with_ann().await;
    let bearer = format!("Bearer {}", member_of(&state, FIRST, "ann").await);
    let app = router(state);
    let by_token = async |key: &str, body: &Value| {
        let key = (HeaderName::from_static(IDEMPOTENCY_KEY_HEADER), key);
        let headers = [(header::AUTHORIZATION, bearer.as_str()), key];
        send(&app, Method::POST, "/v1/projects", &headers, Some(body.clone())).await
    };
    let by_page = async |key: &str, body: &Value| {
        let key = [(IDEMPOTENCY_KEY_HEADER, key)];
        asks(&app, &jar, Method::POST, "/v1/projects", &key, Some(body.clone())).await
    };
    let again = |sent: &Sent| sent.headers.contains_key(REPLAYED_HEADER);
    let (shop, blog) =
        (json!({"name": "shop", "repo": "acme/shop"}), json!({"name": "blog", "repo": "acme/blog"}));

    let made = by_token("made-by-token", &shop).await;
    assert_eq!((made.status, again(&made), named(&made.headers)), (StatusCode::CREATED, false, vec![]));
    let given = by_page("made-by-token", &shop).await;
    assert_eq!(
        (given.status, again(&given), named(&given.headers)),
        (StatusCode::CREATED, true, vec![FIRST])
    );

    let made = by_page("made-by-page", &blog).await;
    assert_eq!((made.status, again(&made), named(&made.headers)), (StatusCode::CREATED, false, vec![FIRST]));
    let given = by_token("made-by-page", &blog).await;
    assert_eq!((given.status, again(&given), named(&given.headers)), (StatusCode::CREATED, true, vec![]));
}

#[tokio::test]
async fn a_team_named_on_a_request_changes_nothing() {
    let (state, jar) = with_ann().await;
    let app = router(state);
    let me = asks(&app, &jar, Method::GET, "/v1/me", &[(TEAM_HEADER, OTHER)], None).await;
    assert_eq!((named(&me.headers), team_said(&me)), (vec![FIRST], json!(FIRST)));
    // A bearer token wins over the cookie beside it, and its answers name no team.
    let bearer = format!("Bearer {TOKEN}");
    let more = [("authorization", bearer.as_str()), (TEAM_HEADER, OTHER)];
    let me = asks(&app, &jar, Method::GET, "/v1/me", &more, None).await;
    assert_eq!((named(&me.headers), team_said(&me)), (vec![], json!(FIRST)));
}

/// Everything the router serves that is no operation, by its own word: the pages a person signs in and joins a team
/// on, a server's agent, MCP, the webhooks. A route added later is asked too.
#[tokio::test]
async fn nothing_but_an_operation_names_a_team() {
    let (mut state, _) = with_ann().await;
    state.open_sign_up = true;
    let app = router(state.clone());
    let paths = paths(&app);
    for page in ["/v1/auth/signed-in", "/v1/auth/join", "/v1/agent/claim", "/v1/mcp"] {
        assert!(paths.iter().any(|path| path == page), "{page} is not among {paths:?}");
    }
    // An upload's archive goes past the same check as an operation, and is answered like one.
    let archive = (Method::PUT, uploads::SEND_ROUTE.1);
    let operations: BTreeSet<(Method, String)> = OPERATIONS
        .iter()
        .map(|op| (method(op), op.path))
        .chain([archive])
        .map(|(method, path)| (method, path.replace(['{', '}'], "")))
        .collect();
    for path in paths {
        // A method that an operation's path does not take is answered past that check too, with 405.
        let checked = operations.iter().any(|(_, theirs)| *theirs == path);
        for method in [Method::GET, Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
            let asked = (method, path.clone());
            if operations.contains(&asked) {
                continue;
            }
            // Signed in anew for each, as signing out is one of them.
            let jar = cookie(&signed_in(&state, "ann").await);
            let headers = [("cookie", jar.as_str()), ("origin", HERE)];
            let sent = oauth_tests::send(&app, asked.0.clone(), &path, &headers, "{}").await;
            if checked && sent.status == StatusCode::METHOD_NOT_ALLOWED {
                continue;
            }
            assert_eq!(named(&sent.headers), Vec::<&str>::new(), "{asked:?}: {}", sent.status);
        }
    }
}

/// MCP asks the API for its caller, whose token wins over the cookie beside it.
#[tokio::test]
async fn a_tool_called_over_mcp_names_no_team() {
    let (state, jar) = with_ann().await;
    let bearer = format!("Bearer {}", member_of(&state, FIRST, "ann").await);
    let headers = [
        ("cookie", jar.as_str()),
        ("origin", HERE),
        ("authorization", bearer.as_str()),
        ("accept", "application/json, text/event-stream"),
    ];
    let calls = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "whoami", "arguments": {}}});
    let sent = oauth_tests::send(&router(state), Method::POST, "/v1/mcp", &headers, &calls.to_string()).await;
    assert!(sent.status == StatusCode::OK && sent.body.contains(FIRST), "{} {}", sent.status, sent.body);
    assert_eq!(named(&sent.headers), Vec::<&str>::new());
}
