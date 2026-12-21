//! `preview-identity.feature`: an app run by the real agent that answers with the identity the real router sent it
//! and the key the agent gave it, so a scenario checks one with the other as an app would (decision 0059).

use cucumber::{given, then, when};
use serde_json::Value;
use weft_adapter_crypto::Ed25519Check;
use weft_contracts::{IDENTITY_SECONDS, VisitorClaims};
use weft_domain::base64url;
use weft_ports::{Clock as _, SignatureCheck as _};

use super::builds::through_the_router_with;
use crate::world::Weft;

/// An HTTP server on `$PORT` that answers every GET with `{"identity": <x-weft-identity>, "key":
/// <WEFT_IDENTITY_KEY>}`, either `null` when it has none.
const SERVER: &str = r#"import http.server, json, os

class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        said = {"identity": self.headers.get("x-weft-identity"), "key": os.environ.get("WEFT_IDENTITY_KEY")}
        body = json.dumps(said).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass

http.server.ThreadingHTTPServer(("127.0.0.1", int(os.environ["PORT"])), Handler).serve_forever()
"#;

#[given(regex = r"^the repository (\S+) is an app that says who it was told is looking$")]
fn an_app_saying_who(world: &mut Weft, repo: String) {
    let files = vec![
        ("Procfile".to_owned(), "web: python3 server.py\n".to_owned()),
        ("server.py".to_owned(), SERVER.to_owned()),
    ];
    world.repository = Some((repo, files));
}

/// What the app last answered, to the browser or to a program.
fn what_the_app_said(world: &Weft) -> Value {
    let body = match (&world.answer, &world.page) {
        (Some((_, body)), _) => body.clone(),
        (None, Some(page)) => page.body.clone(),
        (None, None) => panic!("nobody opened the app"),
    };
    serde_json::from_str(&body)
        .unwrap_or_else(|e| panic!("the app did not answer with what it was told ({e}): {body}"))
}

#[then(regex = r#"^the app was told (\S+) opened "([^"]+)", for a minute, signed with its key$"#)]
async fn the_app_was_told(world: &mut Weft, login: String, host: String) {
    let host = super::hosts::scoped_host(world, &host).await;
    let said = what_the_app_said(world);
    let token = said["identity"].as_str().unwrap_or_else(|| panic!("the app was told nobody: {said}"));
    let jwk: Value = serde_json::from_str(said["key"].as_str().expect("the app was given no key")).unwrap();
    assert_eq!((jwk["kty"].as_str(), jwk["crv"].as_str()), (Some("OKP"), Some("Ed25519")), "{jwk}");
    let x = base64url::decode(jwk["x"].as_str().unwrap()).unwrap();
    let public = format!("ed25519:{}", x.iter().map(|b| format!("{b:02x}")).collect::<String>());
    let (kid, claims) =
        VisitorClaims::decode(token, |signed, signature| Ed25519Check.verify(&public, signed, signature))
            .unwrap_or_else(|| panic!("the key the app was given does not check what it was told: {token}"));
    assert_eq!(Some(kid.as_str()), jwk["kid"].as_str());
    assert_eq!((claims.login.as_str(), claims.aud.as_str()), (login.as_str(), host.as_str()));
    assert_eq!(claims.exp - claims.iat, IDENTITY_SECONDS);
    assert!(claims.holds(&host, claims.iat * 1000), "{claims:?}");
}

/// A JWT a visitor made up, naming `login`, signed by nothing the server holds.
fn made_up(login: &str, host: &str) -> String {
    VisitorClaims::github(login, host, 0).encode("made-up", |signed| signed.to_vec())
}

#[when(regex = r#"^an agent opens "([^"]+)" with the bypass token, saying it is "([^"]+)"$"#)]
async fn an_agent_says_who(world: &mut Weft, url: String, login: String) {
    let token = super::bypass::created(world).0;
    let url = super::hosts::scoped_url(world, &url).await;
    let host = url.split('/').next().unwrap_or_default();
    let forged = made_up(&login, host);
    let headers = [("x-weft-protection-bypass", token.as_str()), ("x-weft-identity", forged.as_str())];
    world.answer = Some(through_the_router_with(world, &url, &headers).await);
}

#[when(regex = r#"^a visitor opens "([^"]+)" saying it is "([^"]+)"$"#)]
async fn a_visitor_says_who(world: &mut Weft, url: String, login: String) {
    let url = super::hosts::scoped_url(world, &url).await;
    let forged = made_up(&login, url.split('/').next().unwrap_or_default());
    world.answer = Some(through_the_router_with(world, &url, &[("x-weft-identity", &forged)]).await);
}

#[then("the app was told nobody")]
fn the_app_was_told_nobody(world: &mut Weft) {
    let said = what_the_app_said(world);
    assert_eq!(said["identity"], Value::Null, "{said}");
}

#[when("a minute passes on the server")]
fn a_minute_passes_on_the_server(world: &mut Weft) {
    let clock = world.clock.as_ref().expect("the control plane is not running");
    clock.advance(std::time::Duration::from_secs(60));
    let now = clock.now().as_millis();
    let router = world.router_state.as_ref().expect("no server is connected");
    router.report_load(now).expect("the router could not write its report");
}
