//! All a browser's session may ask for, asked in one go (decisions 0042 and 0200): every row of `callers.txt`, and every
//! page of the control plane that takes a change. No answer holds a variable's value, a token that acts on the API or a
//! key a server calls in with. An operation added later is asked by its row, which it must have; a page added later fails
//! this until it is in `pages`.

use std::collections::BTreeSet;

use axum::http::{Method, StatusCode};
use serde_json::{Map, Value, json};
use weft_adapter_fakes::{FakeGitHub, MemoryMailer, TestMessageAuth};
use weft_contracts::{OPERATIONS, Operation};
use weft_domain::TeamId;
use weft_ports::ActivityStore;

use super::super::asked_at_github::tests::{Away, goes_on_to};
use super::super::oauth::tests::{
    Answer, REDIRECT, VERIFIER, asking, choose, code_in, exchange, register, send,
};
use super::super::open_bodies_tests::paths;
use super::super::session_tests::cookie;
use super::super::tests::{AGENT_TOKEN, TOKEN, method, state};
use super::super::{auth, router, server_key};
use super::table::{Line, Who, rows, table};
use super::world::{SSH_HOST, World, world};

/// The value the session sets, and the password of the database blog is linked to, which its `DATABASE_URL` holds.
const VALUES: [&str; 2] = ["m4rker-of-a-variable", "acme-db-password"];
const HERE: &str = "http://cp.weft.test";

/// A form or a JSON body a page takes, and what a session that sends it is answered.
struct Page {
    method: Method,
    path: String,
    says: String,
    answers: u16,
}

fn page(path: &str, says: &(impl ToString + ?Sized), answers: u16) -> Page {
    Page { method: Method::POST, path: path.to_owned(), says: says.to_string(), answers }
}

/// The world, with a GitHub to go to, a mailbox and a report form, and `acme-ann`'s browser having set the marker.
async fn marked() -> (World, MemoryMailer) {
    let (mut world, mailer) = (world().await, MemoryMailer::default());
    let state = world.state.clone().with_github(FakeGitHub::default()).with_mailer(mailer.clone());
    world.state = state.with_github_webhook(TestMessageAuth::new("whsec"));
    world.state.open_sign_up = true;
    world.app = router(world.state.clone());
    let set = operation("env.set");
    for project in ["acme-shop", "acme-blog"] {
        for environment in ["production", "preview"] {
            let says =
                json!({"name": project, "key": "MARKER", "value": VALUES[0], "environments": environment});
            let (status, answer) = world.ask(Who::MembersBrowser, set, says.as_object().unwrap()).await;
            assert_eq!(status, StatusCode::OK, "{answer}");
        }
    }
    (world, mailer)
}

fn operation(id: &str) -> &'static Operation {
    OPERATIONS.iter().find(|op| op.id == id).unwrap()
}

/// What `answer` holds that no session is given. A token or a key is known by what the control plane takes it for, so one
/// of a kind made later is found too.
async fn found(world: &World, answer: &str) -> Vec<&'static str> {
    let mut found = Vec::new();
    if VALUES.iter().any(|value| answer.contains(value)) {
        found.push("a variable's value");
    }
    let words = answer.split(|c: char| !c.is_ascii_alphanumeric() && !"-_.".contains(c));
    let words: BTreeSet<&str> = words.map(|word| word.trim_matches('.')).filter(|w| w.len() >= 16).collect();
    for word in words {
        if auth::by_token(&world.state, word).await.is_ok() {
            found.push("a token for the API");
        }
        if word == AGENT_TOKEN || server_key::checked(&world.state, word).is_some() {
            found.push("a server's key");
        }
    }
    found
}

/// Every operation asked as `who`, once for each row, and each that answered with something no session is given.
async fn walked(world: &World, who: Who) -> BTreeSet<(&'static str, &'static str)> {
    let (mut given, mut wrong) = (BTreeSet::new(), Vec::new());
    for line in &table() {
        let row = match line {
            Line::Row(row) => row,
            Line::Meanwhile(happens) => {
                world.meanwhile(happens).await;
                continue;
            }
        };
        let sent = world.sent(who, row.op, &world.filled(who, &row.says)).await;
        let body = String::from_utf8(sent.body).unwrap();
        let answer = serde_json::from_str(&body).unwrap_or(Value::Null);
        // Asked well, or what it is not answered would say nothing.
        let expected =
            if row.may.contains(&who) { row.first.is(sent.status, &answer) } else { sent.status == 403 };
        if !expected {
            wrong.push(format!("{} {}: {} {body}", row.op.id, row.says, sent.status));
        }
        let all = format!("{:?}\n{body}", sent.headers);
        given.extend(found(world, &all).await.into_iter().map(|what| (row.op.id, what)));
    }
    assert!(wrong.is_empty(), "not what callers.txt says:\n{}", wrong.join("\n"));
    given
}

#[tokio::test]
async fn no_operation_gives_a_browser_s_session_a_value_a_token_or_a_server_s_key() {
    let (world, _) = marked().await;
    assert_eq!(walked(&world, Who::MembersBrowser).await, BTreeSet::new());
}

/// The control: the same walk with the same member's own token finds each of the three, where the decisions say.
#[tokio::test]
async fn the_walk_finds_what_a_member_s_own_token_is_given() {
    let (world, _) = marked().await;
    let given = [
        ("env.pull", "a variable's value"),
        ("servers.install_script", "a server's key"),
        ("tokens.create", "a token for the API"),
    ];
    assert_eq!(walked(&world, Who::Member).await, BTreeSet::from(given));
}

/// Every page that takes a change, with what it takes, in the order it is sent: signing out ends the session.
async fn pages(world: &World, mailer: &MemoryMailer) -> Vec<Page> {
    let who = Who::MembersBrowser;
    let ask = async |id: &str, says: Value| {
        let (status, answer) = world.ask(who, operation(id), says.as_object().unwrap()).await;
        assert!(status.is_success(), "{id}: {answer}");
        answer
    };
    ask("alerts.add", json!({"address": "ann@acme.example"})).await;
    let mail = mailer.sent().pop().unwrap().text;
    let confirms =
        mail.split_once("/alerts/confirm?").unwrap().1.split_whitespace().next().unwrap().to_owned();
    // With no bucket of the team's, an archive is sent to the control plane.
    ask("storage.disconnect", json!({})).await;
    let sha256 = weft_adapter_crypto::sha256_hex(b"abc");
    let upload = ask("uploads.create", json!({"name": "acme-shop", "bytes": "3", "sha256": sha256})).await;
    let upload = format!("/v1/projects/acme-shop/uploads/{}", upload["id"].as_str().unwrap());
    let client = json!({"client_name": "Claude", "redirect_uris": [REDIRECT]});
    let asks = asking(&register(&world.app, "Claude", &[REDIRECT]).await, REDIRECT, "its-own-state");
    let report = json!({"address": "https://www.acme-shop.com/", "reason": "phishing", "details": "A card."});
    let lists = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
    let app = json!({"framework": "next", "productions": 1, "previews": 2, "monthly_bandwidth_gb": 50,
        "database": "none"});
    let bill = json!({"team_seats": 3, "monthly_bandwidth_gb": 200, "function_gb_hours": 40,
        "function_invocations": 2000000, "image_optimizations": 8000, "build_minutes": 120});
    vec![
        Page { method: Method::PUT, ..page(&upload, "abc", 200) },
        page("/v1/auth/cli", "port=50123&state=abcdef0123456789abcd", 200),
        page("/v1/auth/members", "login=mallory", 200),
        page("/oauth/authorize", &format!("{asks}&access=full&decision=allow"), 200),
        page("/oauth/authorize", &format!("{asks}&access=read&decision=allow"), 303),
        page("/oauth/register", &client, 201),
        // What a client or the command line exchanges, which no page of ours holds: a code only the redirect carries.
        page("/oauth/token", "grant_type=authorization_code&code=made-up", 400),
        page("/v1/auth/cli/token", &json!({"code": "made-up", "verifier": VERIFIER}), 401),
        page("/v1/auth/join", "own=yes", 200),
        page("/alerts/confirm", &confirms, 200),
        page("/report", &report, 201),
        page("/v1/feedback", &json!({"category": "idea", "message": "More.", "page": "/"}), 204),
        page("/v1/client-errors", &json!({"type": "Error", "message": "It broke."}), 204),
        // MCP takes a bearer token alone, and GitHub and Stripe sign what they send.
        page("/v1/mcp", &lists, 401),
        page("/v1/mcp/keyless", &lists, 200),
        page("/v1/webhooks/github", "{}", 401),
        page("/v1/webhooks/stripe", "{}", 400),
        page("/api/tools/vercel-json-check", &json!({"vercel_json": {"regions": ["iad1"]}}), 200),
        page("/api/tools/vercel-savings", &bill, 200),
        page("/api/tools/vps-size", &app, 200),
        page("/api/tools/domain-check", &json!({"domain": "www.shop.example"}), 200),
        page("/api/tools/nextjs-dockerfile", &json!({"package_manager": "pnpm", "node_major": 22}), 200),
        page("/v1/auth/sign-out", "", 303),
    ]
}

/// Every method and path the router takes a change on that is no operation, by its own word: asked with the operator's
/// token, whatever takes none of it answers `405`. A server's agent is asked for its own credential on its own.
async fn takes_a_change() -> BTreeSet<(Method, String)> {
    let app = router(state());
    let operations: BTreeSet<_> =
        OPERATIONS.iter().map(|op| (method(op), op.path.replace(['{', '}'], ""))).collect();
    let bearer = format!("Bearer {TOKEN}");
    let operators = [("authorization", bearer.as_str())];
    let mut takes = BTreeSet::new();
    for path in paths(&app) {
        for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
            let asked = (method.clone(), path.clone());
            if operations.contains(&asked) {
                continue;
            }
            if send(&app, method, &path, &operators, "").await.status != StatusCode::METHOD_NOT_ALLOWED {
                takes.insert(asked);
            }
        }
    }
    takes
}

#[tokio::test]
async fn no_page_gives_a_browser_s_session_a_value_a_token_or_a_server_s_key() {
    let (world, mailer) = marked().await;
    let pages = pages(&world, &mailer).await;
    let takes = takes_a_change().await;
    assert!(takes.len() > 30, "the router's Debug no longer lists its paths: {takes:?}");
    let (agents, others): (BTreeSet<_>, BTreeSet<_>) =
        takes.into_iter().partition(|(_, path)| path.starts_with("/v1/agent/"));
    let asked: BTreeSet<_> = pages
        .iter()
        .map(|page| match page.path.split_once("/uploads/") {
            Some(_) => (page.method.clone(), "/v1/projects/name/uploads/id".to_owned()),
            None => (page.method.clone(), page.path.clone()),
        })
        .collect();
    assert_eq!(asked, others, "say in `pages` what a page takes, so a session asks it here");

    let jar = cookie(&world.held[&Who::MembersBrowser]);
    let headers = [("cookie", jar.as_str()), ("origin", HERE)];
    for (method, path) in agents {
        let answer = send(&world.app, method.clone(), &path, &headers, "{}").await;
        assert_eq!(answer.status, StatusCode::UNAUTHORIZED, "{method} {path}: {}", answer.body);
        holds_nothing(&world, &path, &answer).await;
    }
    let mut at_github = Vec::new();
    for Page { method, path, says, answers } in &pages {
        let answer = send(&world.app, method.clone(), path, &headers, says).await;
        assert_eq!(answer.status, *answers, "{method} {path}: {}", answer.body);
        holds_nothing(&world, path, &answer).await;
        if goes_on_to(&answer).starts_with("/v1/auth/github/confirm?") {
            // Off to GitHub, which has yet to say who it is. Nothing is given before that.
            Away::to_github(&world.app, &jar, &answer).await;
            at_github.push(path.as_str());
        }
    }
    assert_eq!(at_github, ["/v1/auth/cli", "/v1/auth/members", "/oauth/authorize"], "what needs a yes there");
}

async fn holds_nothing(world: &World, path: &str, answer: &Answer) {
    let all = format!("{:?}\n{}", answer.headers, answer.body);
    assert_eq!(found(world, &all).await, Vec::<&str>::new(), "{path}: {all}");
}

/// The one thing a session lets in by itself (decision 0241): a client that reads. Its code makes a token that is refused
/// the variables' values and every change there is, and is told no value by what it reads.
#[tokio::test]
async fn a_client_a_session_lets_in_reads_no_value_and_changes_nothing() {
    let (mut world, _) = marked().await;
    let jar = cookie(&world.held[&Who::MembersBrowser]);
    let client = register(&world.app, "Claude", &[REDIRECT]).await;
    let asks = asking(&client, REDIRECT, "its-own-state");
    let back = choose(&world.app, &jar, &asks, "access=read&decision=allow").await;
    let token = exchange(&world.app, &code_in(&back.location()), &client, REDIRECT, VERIFIER).await.json();
    assert_eq!(token["scope"], "read", "{token}");
    world.held.insert(Who::Reader, token["access_token"].as_str().unwrap().to_owned());
    let changes = OPERATIONS.iter().filter(|op| op.method != weft_contracts::Method::Get);
    let refused: BTreeSet<&str> = changes.map(|op| op.id).chain(["env.pull"]).collect();
    for row in rows(&table()) {
        let says: Map<String, Value> = world.filled(Who::Reader, &row.says);
        let (status, answer) = world.ask(Who::Reader, row.op, &says).await;
        if refused.contains(row.op.id) {
            assert_eq!(status, StatusCode::FORBIDDEN, "{} {}: {answer}", row.op.id, row.says);
        }
        assert_eq!(found(&world, &answer.to_string()).await, Vec::<&str>::new(), "{}: {answer}", row.op.id);
    }
}

/// What the activity log says of the two ways round the rule that decision 0200 accepts: who deployed, connected or made
/// something, and no more of what it was than the decision says. A server is named once Weft installs it over SSH.
#[tokio::test]
async fn the_log_says_of_what_a_session_deploys_and_connects_what_decision_0200_says() {
    let (world, _) = marked().await;
    let ask = async |id: &str, says: Value| {
        let (status, answer) = world.ask(Who::MembersBrowser, operation(id), says.as_object().unwrap()).await;
        assert!(status.is_success(), "{id}: {answer}");
        answer
    };
    let log = async || world.state.activity.recent(&TeamId::first(), 500).await.unwrap();
    let before = log().await.len();
    ask("deployments.create", json!({"name": "acme-shop", "branch": "main"})).await;
    let connects =
        json!({"provider": "vultr", "region": "fra1", "max_servers": "3", "token": "provider-token"});
    ask("clouds.connect", connects).await;
    ask("servers.create", json!({"provider": "hetzner"})).await;
    ask("servers.connect", json!({"host": "own.example.com"})).await;
    let server = &world.named["ssh"];
    ask("servers.install", json!({"id": server, "password": "once"})).await;

    let mut entries = log().await;
    entries.truncate(entries.len() - before);
    entries.reverse();
    assert!(entries.iter().all(|entry| entry.by.contains("acme-ann")), "{entries:?}");
    let (sessions, asked): (Vec<_>, Vec<_>) =
        entries.iter().map(|entry| entry.what.as_str()).partition(|what| what.contains("an SSH session"));
    let install = format!("servers.install /v1/servers/{server}/install");
    assert_eq!(
        asked,
        [
            "deployments.create /v1/projects/acme-shop/deployments",
            "clouds.connect /v1/clouds",
            "servers.create /v1/clouds/hetzner/servers",
            "servers.connect /v1/servers",
            install.as_str(),
        ]
    );
    let address = format!("root@{SSH_HOST}:22");
    let named = |what: &&str| what.contains(server.as_str()) && what.contains(&address);
    assert!(sessions.iter().any(named), "{sessions:?}");
}
