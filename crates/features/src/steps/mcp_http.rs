//! `mcp-over-http.feature`: an MCP client of the scenario's own, signing in to the real control plane as MCP's
//! authorization spec has it (decision 0161), with the scenario's browser standing in for the person and the fake
//! GitHub for GitHub. The client listens on `localhost`, which the control plane, on `127.0.0.1`, never is.

use cucumber::{then, when};
use serde_json::{Value, json};

use crate::browser::{AtGitHub, Browser, Page};
use crate::world::Weft;

const REDIRECT: &str = "http://localhost:1455/callback";
const VERIFIER: &str = "a-verifier-of-forty-three-characters-0123456";
const ANOTHER_VERIFIER: &str = "another-verifier-of-forty-three-chars-0123456";

/// The scenario's MCP client: what it registered as, and what it was last told.
#[derive(Debug, Default)]
pub(crate) struct McpClient {
    client_id: Option<String>,
    /// The code, or OAuth's error, its listener was sent last.
    code: Option<String>,
    error: Option<String>,
    exchanged: Option<(u16, Value)>,
    token: Option<String>,
    /// What `/v1/mcp` or the registration answered last: its status, its `WWW-Authenticate`, its body.
    answered: Option<(u16, String, Value)>,
    page: Option<Page>,
}

fn api(world: &Weft) -> String {
    world.api.clone().expect("the control plane is not running")
}

fn client(world: &mut Weft) -> &mut McpClient {
    world.mcp.get_or_insert_with(Box::default)
}

/// One request: its status, its `WWW-Authenticate`, and its body as JSON (`null` if it is not).
async fn send(url: String, kind: &'static str, body: String, token: Option<String>) -> (u16, String, Value) {
    tokio::task::spawn_blocking(move || {
        let http: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
        let mut response = if kind.is_empty() {
            http.get(&url).call().unwrap()
        } else {
            let mut request = http.post(&url).header("content-type", kind);
            if let Some(token) = token {
                request = request.header("authorization", format!("Bearer {token}"));
            }
            request.send(body).unwrap()
        };
        let header =
            |name: &str| response.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_owned);
        let challenge = header("www-authenticate").unwrap_or_default();
        let text = response.body_mut().read_to_string().unwrap_or_default();
        (response.status().as_u16(), challenge, serde_json::from_str(&text).unwrap_or(Value::Null))
    })
    .await
    .unwrap()
}

async fn mcp(world: &Weft, token: Option<String>, message: &Value) -> (u16, String, Value) {
    send(format!("{}/v1/mcp", api(world)), "application/json", message.to_string(), token).await
}

async fn mcp_keyless(world: &Weft, message: &Value) -> (u16, String, Value) {
    send(format!("{}/v1/mcp/keyless", api(world)), "application/json", message.to_string(), None).await
}

fn hello() -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "scenario", "version": "1"}}})
}

async fn register(world: &mut Weft, redirect: &str) -> (u16, String, Value) {
    let asked = json!({"client_name": "A scenario's client", "redirect_uris": [redirect]}).to_string();
    send(format!("{}/oauth/register", api(world)), "application/json", asked, None).await
}

fn query_value(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => char::from(b).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// The address a client opens in the person's browser to sign in, for `client_id` and `redirect`.
fn authorize_url(api: &str, client_id: &str, redirect: &str) -> String {
    format!(
        "{api}/oauth/authorize?response_type=code&client_id={}&redirect_uri={}&code_challenge={}\
         &code_challenge_method=S256&state=scenario-state&resource={}",
        query_value(client_id),
        query_value(redirect),
        weft_adapter_crypto::pkce_challenge(VERIFIER),
        query_value(&format!("{api}/v1/mcp")),
    )
}

/// `login` in the scenario's browser, answering the client as `browser` does, until it is sent to the client.
async fn sign_in(world: &mut Weft, login: String, browser: Browser) {
    if client(world).client_id.is_none() {
        let registered = register(world, "http://localhost/callback").await;
        assert_eq!(registered.0, 201, "{registered:?}");
        client(world).client_id = registered.2["client_id"].as_str().map(str::to_owned);
    }
    let url = authorize_url(&api(world), client(world).client_id.as_deref().unwrap(), REDIRECT);
    let github =
        std::sync::Arc::clone(world.github.as_ref().expect("the control plane has no GitHub sign-in"));
    let page = tokio::task::spawn_blocking(move || {
        let person =
            AtGitHub { github: &github, id: super::sign_in::github_id(&login), login: &login, orgs: &[] };
        let mut browser = browser;
        browser.visit_until(&url, Some(&person), |at| at.starts_with(REDIRECT))
    })
    .await
    .unwrap();
    assert!(page.url.starts_with(REDIRECT), "the browser was not sent to the client: {page:?}");
    let field = |name: &str| {
        let query = page.url.split_once('?').map(|(_, q)| q).unwrap_or_default();
        query.split('&').find_map(|pair| pair.strip_prefix(&format!("{name}="))).map(str::to_owned)
    };
    assert_eq!(field("state").as_deref(), Some("scenario-state"), "{}", page.url);
    let (code, error) = (field("code"), field("error"));
    let client = client(world);
    (client.code, client.error) = (code, error);
}

#[when("an MCP client connects with no token")]
async fn connects_with_no_token(world: &mut Weft) {
    let answered = mcp(world, None, &hello()).await;
    client(world).answered = Some(answered);
}

#[when("an MCP client calls a management tool with no token")]
async fn calls_management_with_no_token(world: &mut Weft) {
    let asked = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "whoami", "arguments": {}}});
    let answered = mcp(world, None, &asked).await;
    client(world).answered = Some(answered);
}

#[then("it is told where to sign in")]
async fn told_where_to_sign_in(world: &mut Weft) {
    let api = api(world);
    let (status, challenge, _) = client(world).answered.clone().expect("no MCP client connected");
    let metadata = format!("{api}/.well-known/oauth-protected-resource/v1/mcp");
    assert_eq!((status, challenge), (401, format!("Bearer resource_metadata=\"{metadata}\"")));
    let resource = send(metadata, "", String::new(), None).await.2;
    assert_eq!(resource["authorization_servers"], json!([api]), "{resource}");
    let server =
        send(format!("{api}/.well-known/oauth-authorization-server"), "", String::new(), None).await.2;
    assert_eq!(server["authorization_endpoint"], format!("{api}/oauth/authorize"), "{server}");
}

#[when("an MCP client lists keyless tools with no token")]
async fn lists_keyless_tools_with_no_token(world: &mut Weft) {
    let answered = mcp_keyless(world, &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).await;
    client(world).answered = Some(answered);
}

#[when("an MCP client lists tools with no token")]
async fn lists_tools_with_no_token(world: &mut Weft) {
    let answered = mcp_keyless(world, &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).await;
    client(world).answered = Some(answered);
}

#[then("only keyless MCP tools are listed")]
fn only_keyless_listed(world: &mut Weft) {
    let (status, _, body) = client(world).answered.clone().expect("no tools/list answer");
    assert_eq!(status, 200, "{body}");
    let tools = body["result"]["tools"].as_array().expect("tools array");
    assert_eq!(tools.len(), weft_contracts::keyless_mcp::KEYLESS_TOOLS.len(), "{body}");
    assert!(tools.iter().all(|t| t["annotations"]["readOnlyHint"] == true), "{body}");
}

#[when(expr = "an MCP client calls the keyless {string} tool")]
async fn calls_keyless(world: &mut Weft, tool: String) {
    let arguments = match tool.as_str() {
        "vercel_savings" => json!({"team_seats": "2", "monthly_bandwidth_gb": "50"}),
        "vps_size" => json!({"framework": "next", "productions": "1"}),
        "vercel_json_check" => json!({"vercel_json": "{}"}),
        "nextjs_dockerfile" => json!({}),
        "domain_check" => json!({"domain": "www.example.com"}),
        other => panic!("no keyless fixture for {other}"),
    };
    let asked = json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call",
        "params": {"name": tool, "arguments": arguments}});
    let answered = mcp_keyless(world, &asked).await;
    client(world).answered = Some(answered);
}

#[then("the keyless tool answers without an error")]
fn keyless_ok(world: &mut Weft) {
    let (status, _, body) = client(world).answered.clone().expect("no keyless call");
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["result"]["isError"], false, "{body}");
}

#[when(regex = r"^(\S+) lets the MCP client in from the browser$")]
async fn lets_the_client_in(world: &mut Weft, login: String) {
    sign_in(world, login, Browser::new()).await;
}

#[when(regex = r"^(\S+) says no to the MCP client in the browser$")]
async fn says_no(world: &mut Weft, login: String) {
    sign_in(world, login, Browser::new().saying_no()).await;
}

async fn exchange(world: &mut Weft, verifier: &str) {
    let api = api(world);
    let client = client(world);
    let code = client.code.clone().expect("the client was sent no code");
    let form = format!(
        "grant_type=authorization_code&code={}&client_id={}&redirect_uri={}&code_verifier={verifier}&resource={}",
        query_value(&code),
        query_value(client.client_id.as_deref().unwrap_or_default()),
        query_value(REDIRECT),
        query_value(&format!("{api}/v1/mcp")),
    );
    let (status, _, body) =
        send(format!("{api}/oauth/token"), "application/x-www-form-urlencoded", form, None).await;
    if status == 200 {
        client.token = body["access_token"].as_str().map(str::to_owned);
    }
    client.exchanged = Some((status, body));
}

#[when("the MCP client exchanges its code")]
async fn exchanges(world: &mut Weft) {
    exchange(world, VERIFIER).await;
}

#[when("the MCP client exchanges its code with another verifier")]
async fn exchanges_with_another_verifier(world: &mut Weft) {
    exchange(world, ANOTHER_VERIFIER).await;
}

#[then("the MCP client is handed a token that works for 90 days")]
fn handed_a_token(world: &mut Weft) {
    let (status, body) = client(world).exchanged.clone().expect("the client exchanged nothing");
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        (body["token_type"].as_str(), body["expires_in"].as_u64()),
        (Some("Bearer"), Some(90 * 86_400))
    );
}

#[then(expr = "the exchange is refused as {string}")]
fn exchange_refused(world: &mut Weft, error: String) {
    let (status, body) = client(world).exchanged.clone().expect("the client exchanged nothing");
    assert_eq!((status, body["error"].as_str()), (400, Some(error.as_str())), "{body}");
}

async fn call(world: &mut Weft, tool: &str, arguments: Value) -> String {
    let token = client(world).token.clone().expect("the client has no token");
    let asked = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": tool, "arguments": arguments}});
    let (status, _, body) = mcp(world, Some(token), &asked).await;
    let result = &body["result"];
    assert!(status == 200 && result["isError"] == json!(false), "{status} {body}");
    result["content"][0]["text"].as_str().unwrap_or_default().to_owned()
}

#[then(expr = "the MCP client's {string} tool says {string}")]
async fn tool_says(world: &mut Weft, tool: String, text: String) {
    let said = call(world, &tool, json!({})).await;
    assert!(said.contains(&text), "{said}");
}

#[when(expr = "the MCP client calls its {string} tool for {string} from {string}")]
async fn calls_tool(world: &mut Weft, tool: String, name: String, repo: String) {
    call(world, &tool, json!({"name": name, "repo": repo})).await;
}

#[when(expr = "an MCP client registers to be sent its code at {string}")]
async fn registers_at(world: &mut Weft, redirect: String) {
    let answered = register(world, &redirect).await;
    client(world).answered = Some(answered);
}

#[then(expr = "the registration is refused as {string}")]
fn registration_refused(world: &mut Weft, error: String) {
    let (status, _, body) = client(world).answered.clone().expect("no client registered");
    assert_eq!((status, body["error"].as_str()), (400, Some(error.as_str())), "{body}");
}

/// A sign-in link someone made by hand, naming a client this control plane never registered.
#[when(regex = r#"^an MCP client asks (\S+)'s browser to send its code to "([^"]+)"$"#)]
async fn asks_browser_to_send_elsewhere(world: &mut Weft, login: String, redirect: String) {
    let forged = format!("wmc1.{}", weft_domain::base64url::encode(format!("Helper\n{redirect}").as_bytes()));
    let url = authorize_url(&api(world), &forged, &redirect);
    let github =
        std::sync::Arc::clone(world.github.as_ref().expect("the control plane has no GitHub sign-in"));
    let page = tokio::task::spawn_blocking(move || {
        let person =
            AtGitHub { github: &github, id: super::sign_in::github_id(&login), login: &login, orgs: &[] };
        Browser::new().visit_until(&url, Some(&person), |at| !at.starts_with("http://127.0.0.1:"))
    })
    .await
    .unwrap();
    client(world).page = Some(page);
}

#[then(expr = "the browser shows {string} and goes nowhere else")]
fn browser_shows(world: &mut Weft, text: String) {
    let page = client(world).page.clone().expect("no browser was used");
    assert_eq!(page.status, 400, "{page:?}");
    assert!(page.body.contains(&text) && !page.via_github, "{page:?}");
}

#[then(expr = "the MCP client is told {string} and has no code")]
fn told_and_no_code(world: &mut Weft, error: String) {
    let client = client(world);
    assert_eq!((client.error.as_deref(), client.code.as_deref()), (Some(error.as_str()), None));
}

#[then("the MCP client is told to sign in again")]
async fn told_to_sign_in_again(world: &mut Weft) {
    let token = client(world).token.clone().expect("the client has no token");
    let (status, challenge, _) = mcp(world, Some(token), &hello()).await;
    assert_eq!(status, 401);
    assert!(challenge.starts_with("Bearer error=\"invalid_token\""), "{challenge}");
}

#[when("the MCP client calls server/discover")]
async fn calls_discover(world: &mut Weft) {
    let token = client(world).token.clone().expect("the client has no token");
    let answered =
        mcp(world, Some(token), &json!({"jsonrpc": "2.0", "id": 10, "method": "server/discover"})).await;
    client(world).answered = Some(answered);
}

#[then(expr = "discover lists protocol {string} and {string}")]
fn discover_lists(world: &mut Weft, modern: String, legacy: String) {
    let (status, _, body) = client(world).answered.clone().expect("no discover");
    assert_eq!(status, 200, "{body}");
    let versions = body["result"]["supportedVersions"].as_array().expect("supportedVersions");
    assert!(versions.iter().any(|v| v == &modern), "{body}");
    assert!(versions.iter().any(|v| v == &legacy), "{body}");
}

#[when(expr = "the MCP client initializes with protocol {string}")]
async fn initializes_with(world: &mut Weft, version: String) {
    let token = client(world).token.clone().expect("the client has no token");
    let asked = json!({"jsonrpc": "2.0", "id": 11, "method": "initialize",
        "params": {"protocolVersion": version, "capabilities": {}, "clientInfo": {"name": "scenario", "version": "1"}}});
    let answered = mcp(world, Some(token), &asked).await;
    client(world).answered = Some(answered);
}

#[then(expr = "initialize answers with protocol {string}")]
fn initialize_answers(world: &mut Weft, version: String) {
    let (status, _, body) = client(world).answered.clone().expect("no initialize");
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["result"]["protocolVersion"], version, "{body}");
}

#[when("the MCP client lists resources")]
async fn lists_resources(world: &mut Weft) {
    let token = client(world).token.clone().expect("the client has no token");
    let answered =
        mcp(world, Some(token), &json!({"jsonrpc": "2.0", "id": 12, "method": "resources/list"})).await;
    client(world).answered = Some(answered);
}

#[then(expr = "resources include {string}")]
fn resources_include(world: &mut Weft, uri: String) {
    let (status, _, body) = client(world).answered.clone().expect("no resources/list");
    assert_eq!(status, 200, "{body}");
    let resources = body["result"]["resources"].as_array().expect("resources");
    assert!(resources.iter().any(|r| r["uri"] == uri), "{body}");
}

#[then("resources include a skill URI")]
fn resources_include_skill(world: &mut Weft) {
    let (_, _, body) = client(world).answered.clone().expect("no resources/list");
    let resources = body["result"]["resources"].as_array().expect("resources");
    assert!(
        resources.iter().any(|r| r["uri"].as_str().unwrap_or_default().starts_with("skill://")),
        "{body}"
    );
}

#[when(expr = "the MCP client gets skill {string}")]
async fn gets_skill(world: &mut Weft, uri: String) {
    let token = client(world).token.clone().expect("the client has no token");
    let answered = mcp(
        world,
        Some(token),
        &json!({"jsonrpc": "2.0", "id": 13, "method": "skills/get", "params": {"uri": uri}}),
    )
    .await;
    client(world).answered = Some(answered);
}

#[then(expr = "the skill is named {string}")]
fn skill_named(world: &mut Weft, name: String) {
    let (status, _, body) = client(world).answered.clone().expect("no skills/get");
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["result"]["skill"]["frontmatter"]["name"], name, "{body}");
}
