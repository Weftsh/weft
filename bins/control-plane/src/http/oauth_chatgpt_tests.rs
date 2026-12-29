//! ChatGPT let in to read, and never to do more (decision 0241): held by where the code of a sign-in goes, on the page, on
//! the form sent by hand and on the code itself. And who answered, which every client is told (`iss`, RFC 9207).

use std::sync::Arc;

use axum::Router;
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use weft_adapter_fakes::FakeGitHub;
use weft_contracts::{OPERATIONS, read_only};
use weft_domain::oauth::IssuedCode;

use super::oauth::tests::{
    Answer, REDIRECT, VERIFIER, allowed, answer, asking, browser, choose, code_in, exchange, register, send,
};
use super::pages::form_field;
use super::tests::{State, authed, call, state};
use super::{codes, router};

const CHATGPT: &str = "https://chatgpt.com/connector_platform_oauth_redirect";
const CLAUDE: &str = "https://claude.ai/api/mcp/auth_callback";

/// Octocat's browser on a team with `shop`, and a client that registered every address there is.
struct Chat {
    state: State,
    app: Router,
    github: Arc<FakeGitHub>,
    jar: String,
    client: String,
}

async fn chat() -> Chat {
    let github = Arc::new(FakeGitHub::default());
    let state = state().with_github(Arc::clone(&github));
    let jar = browser(&state, "octocat", true).await;
    let app = router(state.clone());
    let made = json!({"name": "shop", "repo": "acme/shop"});
    assert_eq!(authed(&app, Method::POST, "/v1/projects", Some(made)).await.0, StatusCode::CREATED);
    let client = register(&app, "ChatGPT", &[CHATGPT, CLAUDE, "http://127.0.0.1/callback"]).await;
    Chat { state, app, github, jar, client }
}

impl Chat {
    fn asks(&self, redirect: &str) -> String {
        asking(&self.client, redirect, "its-state")
    }

    async fn page(&self, asks: &str) -> Answer {
        send(&self.app, Method::GET, &format!("/oauth/authorize?{asks}"), &[("cookie", &self.jar)], "").await
    }

    async fn token(&self, to: &str, redirect: &str) -> Answer {
        exchange(&self.app, &code_in(to), &self.client, redirect, VERIFIER).await
    }
}

fn policy(page: &Answer) -> &str {
    page.headers[header::CONTENT_SECURITY_POLICY].to_str().unwrap()
}

#[tokio::test]
async fn registers_chatgpts_address_letter_for_letter_and_none_like_it() {
    let app = router(state());
    let asked = json!({"redirect_uris": ["https://chatgpt.com/connector/oauth/abc", CHATGPT]}).to_string();
    let registered = send(&app, Method::POST, "/oauth/register", &[], &asked).await;
    assert_eq!(registered.status, StatusCode::CREATED, "{}", registered.body);
    assert_eq!(registered.json()["redirect_uris"], json!([CHATGPT]));
    for like in [
        "https://chatgpt.com/connector/oauth/abc",
        "https://chatgpt.com/connector_platform_oauth_redirect/",
        "https://chatgpt.com/connector_platform_oauth_redirect?next=elsewhere",
        "http://chatgpt.com/connector_platform_oauth_redirect",
        "https://chatgpt.com:8443/connector_platform_oauth_redirect",
        "https://chatgpt.com.evil.example/connector_platform_oauth_redirect",
        "https://chat.openai.com/connector_platform_oauth_redirect",
    ] {
        let asked = json!({"redirect_uris": [like]}).to_string();
        let refused = send(&app, Method::POST, "/oauth/register", &[], &asked).await;
        let why = (refused.status, refused.json()["error"].clone());
        assert_eq!(why, (StatusCode::BAD_REQUEST, json!("invalid_redirect_uri")), "{like}");
    }
}

#[tokio::test]
async fn chatgpt_is_offered_reading_alone_and_others_all_they_were() {
    let chat = chat().await;
    for more in ["", "&scope=team"] {
        let page = chat.page(&format!("{}{more}", chat.asks(CHATGPT))).await;
        assert_eq!(page.status, StatusCode::OK, "{}", page.body);
        assert!(page.body.contains("<h1>Let chatgpt.com in</h1>"), "{}", page.body);
        assert!(page.body.contains("<strong>chatgpt.com</strong> asks to reach your team"), "{}", page.body);
        let radios: Vec<_> = page.body.split("<input type=\"radio\"").skip(1).collect();
        assert!(radios.len() == 2 && radios[0].contains("value=\"read\" required checked"), "{radios:?}");
        assert!(radios[1].contains("value=\"some\"") && !page.body.contains("Do everything"), "{radios:?}");
        assert!(policy(&page).contains("form-action 'self' https://chatgpt.com;"), "{}", policy(&page));
    }
    let claude = chat.page(&chat.asks(CLAUDE)).await;
    let sites = "form-action 'self' https://claude.ai https://claude.com;";
    assert!(claude.body.contains("Do everything you can") && policy(&claude).contains(sites));
    assert!(chat.page(&chat.asks(REDIRECT)).await.body.contains("Do everything you can"));
}

/// One client, two addresses: what it may be let do goes by where this code goes, not by who it says it is.
#[tokio::test]
async fn everything_sent_by_hand_for_chatgpt_is_refused_and_the_same_client_gets_it_on_the_persons_machine() {
    let chat = chat().await;
    let refused = choose(&chat.app, &chat.jar, &chat.asks(CHATGPT), "access=full&decision=allow").await;
    assert_eq!((refused.status, refused.location()), (StatusCode::UNPROCESSABLE_ENTITY, String::new()));
    assert!(refused.body.contains("It can only be let in to read"), "{}", refused.body);
    assert!(refused.body.contains("Let chatgpt.com in") && !refused.headers.contains_key(header::SET_COOKIE));

    let to = allowed(&chat.app, &chat.github, ("octocat", &chat.jar), &chat.asks(REDIRECT)).await;
    assert_eq!(chat.token(&to, REDIRECT).await.json()["scope"], "team");

    // A code that says everything all the same, under our own seal, is worth nothing at ChatGPT's address.
    let mut code: Value = {
        let to = allowed(&chat.app, &chat.github, ("octocat", &chat.jar), &chat.asks(REDIRECT)).await;
        codes::MCP.open(&chat.state, &code_in(&to)).unwrap()
    };
    code["redirect"] = json!(CHATGPT);
    let code: IssuedCode = serde_json::from_value(code).unwrap();
    let sealed = codes::MCP.seal(&chat.state, &code);
    let refused = exchange(&chat.app, &sealed, &chat.client, CHATGPT, VERIFIER).await;
    assert_eq!(refused.json()["error"], "invalid_grant", "{}", refused.body);
}

#[tokio::test]
async fn chatgpt_let_in_is_shown_the_reads_and_refused_all_the_rest() {
    let chat = chat().await;
    let back = choose(&chat.app, &chat.jar, &chat.asks(CHATGPT), "access=read&decision=allow").await;
    let token = chat.token(&back.location(), CHATGPT).await.json();
    assert_eq!(token["scope"], "read", "{token}");
    let bearer = token["access_token"].as_str();
    let say = async |method: &str, params: Value| {
        let message = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        call(&chat.app, Method::POST, "/v1/mcp", Some(message), bearer).await.1
    };
    let listed = say("tools/list", json!({})).await;
    let mut tools: Vec<_> =
        listed["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    let mut reads: Vec<_> =
        OPERATIONS.iter().filter(|op| read_only::reads(op)).map(|op| op.mcp_tool).collect();
    tools.sort_unstable();
    reads.sort_unstable();
    assert_eq!(tools, reads);
    for tool in ["start_checkout", "open_billing_portal", "pull_env", "set_env", "create_token", "deploy"] {
        let op = OPERATIONS.iter().find(|op| op.mcp_tool == tool).unwrap();
        let said = say("tools/call", json!({"name": tool, "arguments": {"name": "shop"}})).await.to_string();
        assert!(said.contains(read_only::ONLY_READS), "{tool}: {said}");
        let method: Method = op.method.as_str().parse().unwrap();
        let path = op.path.replace("{name}", "shop").replace(['{', '}'], "");
        let (status, refused) = call(&chat.app, method, &path, Some(json!({})), bearer).await;
        assert_eq!((status, &refused["message"]), (StatusCode::FORBIDDEN, &json!(read_only::ONLY_READS)));
    }
}

/// Every answer sent to a client says who answered, letter for letter as the metadata names it, and at every address.
/// (Who left the team at GitHub's page is in `oauth_github_tests.rs`.)
#[tokio::test]
async fn every_answer_sent_back_says_who_answered() {
    let chat = chat().await;
    let metadata = send(&chat.app, Method::GET, "/.well-known/oauth-authorization-server", &[], "").await;
    let metadata = metadata.json();
    assert_eq!(metadata["authorization_response_iss_parameter_supported"], json!(true));
    let stranger = browser(&chat.state, "monalisa", false).await;
    let says_who = |to: &str, redirect: &str, holds: &str| {
        let (at, query) = to.split_once('?').unwrap();
        assert!(at == redirect && query.contains(holds), "{holds}: {to}");
        assert_eq!(form_field(query, "iss").as_deref(), metadata["issuer"].as_str(), "{to}");
        assert_eq!(form_field(query, "state").as_deref(), Some("its-state"), "{to}");
        assert_eq!(to.matches("iss=").count(), 1, "{to}");
    };
    for redirect in [CHATGPT, CLAUDE, REDIRECT] {
        let asks = chat.asks(redirect);
        let read = choose(&chat.app, &chat.jar, &asks, "access=read&decision=allow").await.location();
        says_who(&read, redirect, "code=");
        assert_eq!(chat.token(&read, redirect).await.status, StatusCode::OK, "{redirect}");
        if redirect != CHATGPT {
            let full = allowed(&chat.app, &chat.github, ("octocat", &chat.jar), &asks).await;
            says_who(&full, redirect, "code=");
        }
        says_who(&answer(&chat.app, &chat.jar, &asks, "deny").await.location(), redirect, "access_denied");
        says_who(&answer(&chat.app, &stranger, &asks, "allow").await.location(), redirect, "access_denied");
        for (from, to, error) in [
            ("response_type=code", "response_type=token", "unsupported_response_type"),
            ("method=S256", "method=plain", "invalid_request"),
            ("resource=", "resource=https%3A%2F%2Fevil.example%2F", "invalid_target"),
        ] {
            says_who(&chat.page(&asks.replace(from, to)).await.location(), redirect, error);
        }
    }
    // What does not check out is said on Weft's own page, and goes nowhere.
    let page = chat.page(&chat.asks("https://chatgpt.com/connector/oauth/abc")).await;
    assert_eq!((page.status, page.location()), (StatusCode::BAD_REQUEST, String::new()));
}
