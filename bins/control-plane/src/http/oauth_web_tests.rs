//! A client on the web let in to read alone (decision 0241), tried the way an attacker would: a look-alike address, a form
//! with its choice left out or another team's project in it, a code asked for more than was allowed, and a project made
//! with the name of one it was let read. What it may call at all is in `callers.txt`, asked of every operation there is.

use std::sync::Arc;

use axum::Router;
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use weft_adapter_fakes::{AccountRead, FakeGitHub};
use weft_domain::oauth::McpClient;
use weft_domain::{ClientAccess, ProjectId, TeamId};

use super::oauth::tests::{
    Answer, REDIRECT, VERIFIER, allowed, asking, browser, choose, code_in, exchange, register, send,
};
use super::router;
use super::tests::{State, authed, call, state};

const WEB: &str = "https://claude.ai/api/mcp/auth_callback";

/// The token of a client `login`, made a member of `team`, let in to do what `access` says.
pub(super) async fn let_in_as(state: &State, team: &TeamId, login: &str, access: ClientAccess) -> String {
    let (login, _) = state.accounts().add_member(team, login).await.unwrap();
    let client = McpClient::register(Some("Claude"), &[WEB]).unwrap();
    let account = weft_testkit::github_account(&login);
    state.accounts().issue_client_token(team, &account, &client, access).await.unwrap().token
}

/// Octocat's browser on a team with `shop` and `blog`, and Claude, registered from claude.ai.
struct Web {
    state: State,
    app: Router,
    github: Arc<FakeGitHub>,
    jar: String,
    client: String,
}

async fn web() -> Web {
    let github = Arc::new(FakeGitHub::default());
    let state = state().with_github(Arc::clone(&github));
    let jar = browser(&state, "octocat", true).await;
    let app = router(state.clone());
    for name in ["shop", "blog"] {
        make(&app, name).await;
    }
    let client = register(&app, "Claude", &[WEB]).await;
    Web { state, app, github, jar, client }
}

async fn make(app: &Router, name: &str) {
    let made = json!({"name": name, "repo": format!("acme/{name}")});
    assert_eq!(authed(app, Method::POST, "/v1/projects", Some(made)).await.0, StatusCode::CREATED);
}

impl Web {
    async fn id(&self, name: &str) -> ProjectId {
        self.state.projects().get(&TeamId::first(), name).await.unwrap().id
    }

    fn asks(&self) -> String {
        asking(&self.client, WEB, "claudes-state")
    }

    /// The page the person is asked on.
    async fn page(&self) -> Answer {
        let path = format!("/oauth/authorize?{}", self.asks());
        send(&self.app, Method::GET, &path, &[("cookie", &self.jar)], "").await
    }

    /// What claude.ai is given once the person sent the page's form with `fields`.
    async fn given(&self, fields: &str) -> Value {
        let back = choose(&self.app, &self.jar, &self.asks(), &format!("{fields}&decision=allow")).await;
        assert_eq!(back.status, StatusCode::SEE_OTHER, "{}", back.body);
        self.token(&back.location()).await
    }

    /// The same, once their browser was sent on `to` claude.ai.
    async fn token(&self, to: &str) -> Value {
        assert!(to.starts_with(&format!("{WEB}?code=")) && to.ends_with("&state=claudes-state"), "{to}");
        let token = exchange(&self.app, &code_in(to), &self.client, WEB, VERIFIER).await;
        assert_eq!(token.status, StatusCode::OK, "{}", token.body);
        token.json()
    }

    async fn ask(
        &self,
        token: &Value,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        call(&self.app, method, path, body, token["access_token"].as_str()).await
    }
}

fn names(listed: &Value) -> Vec<&str> {
    let mut names: Vec<_> = listed.as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap()).collect();
    names.sort_unstable();
    names
}

#[tokio::test]
async fn the_page_leads_with_the_site_the_code_goes_to_and_offers_reading_first() {
    let web = web().await;
    let page = web.page().await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    assert!(page.body.contains("<h1>Let claude.ai in</h1>"), "{}", page.body);
    assert!(page.body.contains("<strong>claude.ai</strong> asks") && page.body.contains("octocat"));
    let chosen: Vec<_> = page.body.split("<input ").filter(|input| input.contains(" checked")).collect();
    assert_eq!(chosen.len(), 1, "{chosen:?}");
    assert!(chosen[0].contains("value=\"read\""), "{chosen:?}");
    // The answer may take the browser to Claude's own sites and to nobody else's.
    let policy = page.headers[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
    assert!(policy.contains("form-action 'self' https://claude.ai https://claude.com;"), "{policy}");

    // A program on the person's own machine is asked after as it was, with all they can do chosen.
    let here = register(&web.app, "Claude Code", &[REDIRECT]).await;
    let path = format!("/oauth/authorize?{}", asking(&here, REDIRECT, "s"));
    let page = send(&web.app, Method::GET, &path, &[("cookie", &web.jar)], "").await;
    let chosen: Vec<_> = page.body.split("<input ").filter(|input| input.contains(" checked")).collect();
    assert!(chosen.len() == 1 && chosen[0].contains("value=\"full\""), "{chosen:?}");
}

#[tokio::test]
async fn a_form_that_does_not_say_what_the_client_may_do_lets_nobody_in() {
    let web = web().await;
    let theirs = TeamId::parse("team_other").unwrap();
    web.state.accounts().add_member(&theirs, "mallory").await.unwrap();
    let mallory = let_in_as(&web.state, &theirs, "mallory", ClientAccess::Full).await;
    let made = json!({"name": "their-app", "repo": "mallory/app"});
    call(&web.app, Method::POST, "/v1/projects", Some(made), Some(&mallory)).await;
    let another = web.state.projects().get(&theirs, "their-app").await.unwrap().id;
    let shop = web.id("shop").await;
    for (fields, says) in [
        (String::new(), "Choose what it may do"),
        ("access=".to_owned(), "Choose what it may do"),
        ("access=everything".to_owned(), "Choose what it may do"),
        ("access=some".to_owned(), "Tick at least one project"),
        (format!("project={shop}"), "Choose what it may do"),
        (format!("access=some&project={another}"), "One of those projects is gone"),
        (format!("access=some&project={shop}&project={another}"), "One of those projects is gone"),
        ("access=some&project=shop".to_owned(), "One of those projects is gone"),
    ] {
        let back = choose(&web.app, &web.jar, &web.asks(), &format!("{fields}&decision=allow")).await;
        assert_eq!(
            (back.status, back.location()),
            (StatusCode::UNPROCESSABLE_ENTITY, String::new()),
            "{fields}"
        );
        assert!(back.body.contains(says), "{fields}: {}", back.body);
        assert!(!back.body.contains("their-app"), "{fields}: another team's");
    }
}

/// A name is the client's own claim: it is shown as words, in quotes, beside the site that is not.
#[tokio::test]
async fn the_page_shows_a_name_and_a_project_as_words_and_asks_for_no_more_than_twenty() {
    let mut web = web().await;
    web.client = register(&web.app, "Weft\"><script>let_in()</script>", &[WEB]).await;
    let page = web.page().await;
    assert!(!page.body.contains("<script"), "{}", page.body);
    assert!(page.body.contains("\u{201c}Weft&quot;&gt;&lt;script&gt;"), "{}", page.body);
    for n in 0..20 {
        make(&web.app, &format!("app-{n}")).await;
    }
    let every = web.state.projects().list(&TeamId::first()).await.unwrap();
    let ticked: String = every.iter().map(|project| format!("&project={}", project.id)).collect();
    let back = choose(&web.app, &web.jar, &web.asks(), &format!("access=some{ticked}&decision=allow")).await;
    assert_eq!((back.status, back.location()), (StatusCode::UNPROCESSABLE_ENTITY, String::new()));
    assert!(back.body.contains("Tick at most 20 projects"), "{}", back.body);
}

/// What a code lets its client do is sealed in it: nothing the client says when it is exchanged makes it more.
#[tokio::test]
async fn a_client_let_in_to_read_holds_that_whatever_it_asks_for() {
    let web = web().await;
    let more = format!("{}&scope=team", web.asks());
    let back = choose(&web.app, &web.jar, &more, "access=read&decision=allow").await.location();
    let q = super::pages::query_value;
    let body = format!(
        "grant_type=authorization_code&code={}&client_id={}&redirect_uri={}&code_verifier={VERIFIER}&scope=team&access=full",
        q(&code_in(&back)),
        q(&web.client),
        q(WEB)
    );
    let token = send(&web.app, Method::POST, "/oauth/token", &[], &body).await.json();
    assert_eq!(token["scope"], "read", "{token}");
    let (status, refused) =
        web.ask(&token, Method::POST, "/v1/projects/shop/deployments", Some(json!({}))).await;
    assert_eq!((status, &refused["code"]), (StatusCode::FORBIDDEN, &json!("forbidden")), "{refused}");
    let (status, me) = web.ask(&token, Method::GET, "/v1/me", None).await;
    assert_eq!(
        (status, &me["login"], &me["agent"]["access"]),
        (StatusCode::OK, &json!("octocat"), &json!("read")),
        "{me}"
    );
}

#[tokio::test]
async fn a_client_let_read_some_projects_is_told_of_no_other() {
    let web = web().await;
    let token = web.given(&format!("access=some&project={}", web.id("shop").await)).await;
    let (_, listed) = web.ask(&token, Method::GET, "/v1/projects", None).await;
    assert_eq!(names(&listed), ["shop"]);
    assert_eq!(web.ask(&token, Method::GET, "/v1/projects/shop/deployments", None).await.0, StatusCode::OK);
    // One it was not let read and one there is not are answered the same.
    let mut answers = Vec::new();
    for project in ["blog", "nowhere"] {
        let (status, refused) =
            web.ask(&token, Method::GET, &format!("/v1/projects/{project}/logs"), None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
        answers.push(refused);
    }
    assert_eq!(answers[0], answers[1]);
    // It was let read that project, and not whatever is called so later.
    authed(&web.app, Method::DELETE, "/v1/projects/shop", None).await;
    make(&web.app, "shop").await;
    let (status, refused) = web.ask(&token, Method::GET, "/v1/projects/shop", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert_eq!(web.ask(&token, Method::GET, "/v1/projects", None).await.1, json!([]));
}

/// A team's people see which client reads, and what, and end it as they end any token.
#[tokio::test]
async fn a_team_sees_what_each_client_was_let_do_and_can_end_it() {
    let web = web().await;
    let some = web.given(&format!("access=some&project={}", web.id("shop").await)).await;
    web.given("access=read").await;
    web.token(&allowed(&web.app, &web.github, ("octocat", &web.jar), &web.asks()).await).await;
    let (_, listed) = authed(&web.app, Method::GET, "/v1/tokens", None).await;
    let mut seen: Vec<_> =
        listed.as_array().unwrap().iter().map(|t| (t["access"].clone(), t["reads"].clone())).collect();
    seen.sort_by_key(|(access, reads)| format!("{access}{reads}"));
    let (read, full) = (json!("read"), json!("full"));
    assert_eq!(seen, [(full, Value::Null), (read.clone(), json!(["shop"])), (read, Value::Null)], "{listed}");
    let (_, log) = authed(&web.app, Method::GET, "/v1/activity", None).await;
    let log = log.to_string();
    for said in ["and nothing else", "calling itself \\\"Claude\\\" at claude.ai", "act for them"] {
        assert!(log.contains(said), "{said}: {log}");
    }
    let one = listed.as_array().unwrap().iter().find(|t| t["reads"] == json!(["shop"])).unwrap();
    let path = format!("/v1/tokens/{}", one["id"].as_str().unwrap());
    assert_eq!(authed(&web.app, Method::DELETE, &path, None).await.0, StatusCode::OK);
    assert_eq!(web.ask(&some, Method::GET, "/v1/projects", None).await.0, StatusCode::UNAUTHORIZED);
}

/// A page without projects would say the team has none, and one that failed to load is told apart from it.
#[tokio::test]
async fn the_page_is_not_shown_without_projects_while_they_cannot_be_read() {
    let web = web().await;
    let unread = async |why: &str| {
        let page = web.page().await;
        assert_eq!(page.status, StatusCode::SERVICE_UNAVAILABLE, "{}", page.body);
        assert!(page.body.contains("Sign-in failed") && page.body.contains(why), "{}", page.body);
        let sent = choose(&web.app, &web.jar, &web.asks(), "access=read&decision=allow").await;
        assert_eq!((sent.status, sent.body), (page.status, page.body), "as the form's answer is");
    };
    web.state.projects.fail(true);
    unread("the fake projects were told to fail").await;
    web.state.projects.fail(false);
    web.state.accounts.fail_read(AccountRead::Memberships);
    unread("told to fail Memberships").await;
    web.state.accounts.fail_read(None);
    let page = web.page().await;
    assert!(page.status == StatusCode::OK && page.body.contains("shop"), "{}", page.body);

    // Somebody on no team has no project to choose, and is still asked.
    let jar = browser(&web.state, "monalisa", false).await;
    let page = Web { jar, ..web }.page().await;
    assert!(page.status == StatusCode::OK && !page.body.contains("shop"), "{}", page.body);
}
