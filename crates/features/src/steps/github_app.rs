//! `github-app.feature`: Weft's GitHub App, in memory, against the real control plane, the CLI and a browser that
//! signs in at a GitHub in memory; servers played through the agent API with their team's own key.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use cucumber::{given, then, when};
use weft_adapter_fakes::FakeGitHubApp;
use weft_application::ServerKeys;
use weft_contracts::{AgentHello, AssignedJob, Claimed, Work};
use weft_domain::{AccountKind, GitHubLogin, GitHubUser, RepoRef, ServerId, TeamId};
use weft_ports::GitHubError;

use super::projects::{start_control_plane, weft};
use super::push::deliver_event;
use super::sign_in::github_id;
use crate::browser::{AtGitHub, Browser};
use crate::world::{WEBHOOK_SECRET, Weft};

/// What a GitHub App scenario keeps between steps.
#[derive(Debug, Default)]
pub(crate) struct AppScenario {
    pub(crate) github: Arc<FakeGitHubApp>,
    /// Each account the App is installed on, by its installation's id.
    installed: BTreeMap<String, u64>,
    /// The organisations each person is a plain member of (admins are kept by the GitHub in memory).
    member_of: BTreeMap<String, Vec<String>>,
    /// The person who last finished installing the App.
    actor: Option<String>,
    /// Each project a scenario made: its team, and the person who made it.
    projects: BTreeMap<String, (TeamId, String)>,
    /// The server a team's builds go to: its id and its own key.
    server: Option<(String, String)>,
    claimed: Option<AssignedJob>,
    /// The line for the control plane's log after it checked which events the App is sent.
    said: Option<String>,
}

fn app(world: &mut Weft) -> &mut AppScenario {
    world.github_app.as_mut().expect("the control plane has no GitHub App")
}

#[given("the control plane is running with Weft's GitHub App")]
async fn the_control_plane_has_the_app(world: &mut Weft) {
    world.github_app = Some(AppScenario::default());
    start_control_plane(world, true, true).await;
}

#[given(
    regex = r#"^the App is installed on the GitHub account "([^"]+)" with the repositories "([^"]+)" and "([^"]+)"$"#
)]
fn the_app_is_installed(world: &mut Weft, account: String, public: String, private: String) {
    let app = app(world);
    let id = 7 + u64::try_from(app.installed.len()).unwrap();
    app.github.install(id, &account, AccountKind::Organization, &[(&public, false), (&private, true)]);
    app.installed.insert(account, id);
}

/// GitHub gives an account another installation the next time, and the one it had stays linked.
#[given(regex = r#"^the App is uninstalled from "([^"]+)" on GitHub and Weft is not told$"#)]
fn uninstalled_unheard(world: &mut Weft, account: String) {
    let app = app(world);
    app.github.uninstall(app.installed[&account]);
}

#[given(regex = r#"^(\S+) is an admin of the GitHub organisation "([^"]+)"$"#)]
fn is_an_admin(world: &mut Weft, login: String, org: String) {
    world.github.as_ref().expect("the control plane has no sign-in").make_admin(&login, &org);
}

#[given(regex = r#"^(\S+) is a member of the GitHub organisation "([^"]+)", not an admin$"#)]
fn is_a_member(world: &mut Weft, login: String, org: String) {
    app(world).member_of.entry(login).or_default().push(org);
}

/// The browser GitHub sends to the App's Setup URL once `login` installs it on `account`, signing in as them.
async fn finish_installing(world: &mut Weft, login: &str, account: &str) -> crate::browser::Page {
    let api = world.api.clone().expect("the control plane is not running");
    let github = world.github.clone().expect("the control plane has no sign-in");
    let app = app(world);
    let id = app.installed[account];
    app.actor = Some(login.to_owned());
    let orgs = app.member_of.get(login).cloned().unwrap_or_default();
    let login = login.to_owned();
    let url = format!("{api}/v1/github/installed?installation_id={id}&setup_action=install");
    tokio::task::spawn_blocking(move || {
        let orgs: Vec<&str> = orgs.iter().map(String::as_str).collect();
        let person = AtGitHub { github: &github, id: github_id(&login), login: &login, orgs: &orgs };
        Browser::new().visit(&url, Some(&person))
    })
    .await
    .unwrap()
}

#[when(regex = r#"^(\S+) finishes installing the App on "([^"]+)" in the browser$"#)]
async fn finishes_installing(world: &mut Weft, login: String, account: String) {
    world.page = Some(finish_installing(world, &login, &account).await);
}

#[given(regex = r#"^(\S+) linked the App on "([^"]+)" to their team$"#)]
async fn linked(world: &mut Weft, login: String, account: String) {
    let page = finish_installing(world, &login, &account).await;
    assert_eq!(page.url, format!("{}/", world.api.clone().unwrap()), "{}", page.body);
}

#[then("the browser lands on the dashboard")]
fn lands_on_the_dashboard(world: &mut Weft) {
    let page = world.page.as_ref().expect("no browser was used");
    assert_eq!(page.url, format!("{}/", world.api.clone().unwrap()), "{}: {}", page.status, page.body);
}

#[then(expr = "the page says {string}")]
fn the_page_says(world: &mut Weft, text: String) {
    let page = world.page.as_ref().expect("no browser was used");
    assert!(page.body.contains(&text), "{}: {}", page.status, page.body);
}

/// The team `login` acts for, their own when they were on none as they signed in, and a token of theirs for the CLI.
async fn member(world: &Weft, login: &str) -> (TeamId, String) {
    let accounts = world.control_plane.as_ref().expect("the control plane is not running").accounts();
    let person = GitHubUser {
        id: github_id(login),
        login: GitHubLogin::parse(login).unwrap(),
        name: None,
        orgs: BTreeSet::new(),
        teams: BTreeSet::new(),
        admin_of: BTreeSet::new(),
        created_at: None,
    };
    let on = accounts.team_of(&person).await.unwrap().expect("open sign-up gives everyone a team");
    let token = accounts.issue_token(&on.team, &person.account()).await.unwrap().token;
    (on.team, token)
}

async fn repos_of(world: &mut Weft, login: &str) -> String {
    let (_, token) = member(world, login).await;
    let outcome = weft(world, "weft github repos", &token).await;
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    outcome.stdout
}

#[then(regex = r#"^`weft github repos` lists "([^"]+)" and "([^"]+)"$"#)]
async fn the_cli_lists(world: &mut Weft, first: String, second: String) {
    let actor = app(world).actor.clone().expect("nobody installed the App");
    let listed = repos_of(world, &actor).await;
    assert!(listed.contains(&first) && listed.contains(&second), "{listed}");
}

#[then(regex = r"^(\S+)'s team has no repositories from the App$")]
async fn no_repositories(world: &mut Weft, login: String) {
    let listed = repos_of(world, &login).await;
    assert!(listed.contains("reads none"), "{listed}");
}

#[then(regex = r#"^(\S+)'s team's activity log says once that (\S+) "([^"]+)"$"#)]
async fn activity_says_once(world: &mut Weft, login: String, by: String, what: String) {
    let (_, token) = member(world, &login).await;
    let outcome = weft(world, "weft activity", &token).await;
    let said = outcome.stdout.lines().filter(|line| line.contains(&by) && line.contains(&what)).count();
    assert_eq!(said, 1, "{}{}", outcome.stdout, outcome.stderr);
}

async fn a_project(world: &mut Weft, login: &str, name: &str, repo: &str) {
    let (team, token) = member(world, login).await;
    let outcome = weft(world, &format!("weft projects create {name} --repo {repo}"), &token).await;
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    app(world).projects.insert(name.to_owned(), (team, login.to_owned()));
}

#[given(regex = r#"^(\S+)'s team has a project "([^"]+)" from "([^"]+)"$"#)]
async fn has_a_project(world: &mut Weft, login: String, name: String, repo: String) {
    a_project(world, &login, &name, &repo).await;
}

#[given(regex = r#"^(\S+)'s team has a project "([^"]+)" from "([^"]+)" and a connected server$"#)]
async fn has_a_project_and_a_server(world: &mut Weft, login: String, name: String, repo: String) {
    a_project(world, &login, &name, &repo).await;
    let team = app(world).projects[&name].0.clone();
    let server = ServerId::parse(&format!("srv_{login}")).unwrap();
    let state = world.control_plane.as_ref().unwrap();
    let key = ServerKeys { auth: state.server_keys.as_ref() }.issue(&team, &server);
    app(world).server = Some((server.to_string(), key));
}

#[when(regex = r#"^the server claims the build of "([^"]+)"$"#)]
async fn the_server_claims(world: &mut Weft, name: String) {
    let login = app(world).projects[&name].1.clone();
    let (_, token) = member(world, &login).await;
    let outcome = weft(world, &format!("weft deploy {name}"), &token).await;
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    let (server, key) = app(world).server.clone().expect("no server is connected");
    let hello = AgentHello {
        server: server.into(),
        version: Some("0.1.0".into()),
        memory_mb: None,
        cpus: None,
        arch: None,
        address: None,
        folder: None,
        missing: Vec::new().into(),
        wait_seconds: None,
        routes: None,
        updates_itself: false,
        router_down: false,
        edge_ready: false,
        edge_address: None,
        went_back: None,
        apps_silent: None,
        moves: Vec::new().into(),
        runs: false,
        builds_ahead: false,
        takes_folders: false,
        takes_memory: false,
        runs_services: false,
        spreads: false,
        plain_processes: false,
        router_key: None,
        bucket_away: None,
        router_version: None,
        routes_unread: None,
    };
    let url = format!("{}/v1/agent/claim", world.api.clone().unwrap());
    let body = tokio::task::spawn_blocking(move || {
        let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
        let mut response =
            agent.post(&url).header("Authorization", &format!("Bearer {key}")).send_json(hello).unwrap();
        assert_eq!(response.status().as_u16(), 200);
        response.body_mut().read_to_string().unwrap()
    })
    .await
    .unwrap();
    let claimed: Claimed = serde_json::from_str(&body).unwrap();
    app(world).claimed = Some(claimed.job.expect("the server was given no build"));
}

fn token_of(world: &mut Weft) -> Option<String> {
    let job = app(world).claimed.clone().expect("the server claimed nothing");
    let Work::Build { token, .. } = job.work else { panic!("a build") };
    token.map(|t| t.reveal().to_owned())
}

#[then(regex = r#"^the build carries a token GitHub gave for "([^"]+)" alone, to read its contents$"#)]
fn carries_a_token(world: &mut Weft, repo: String) {
    let repo = RepoRef::parse(&repo).unwrap();
    assert_eq!(token_of(world), Some(FakeGitHubApp::token_for(&repo)));
    let app = app(world);
    let id = app.installed[repo.owner()];
    assert_eq!(app.github.tokens_given(), [(id, repo)]);
}

#[then("the build carries no token")]
fn carries_no_token(world: &mut Weft) {
    assert_eq!(token_of(world), None);
    assert_eq!(app(world).github.tokens_given(), []);
}

#[when(regex = r#"^the App delivers a push of "([^"]+)" at commit "([^"]+)" to (\S+)$"#)]
async fn the_app_pushes(world: &mut Weft, branch: String, commit: String, repo: String) {
    let owner = repo.split('/').next().unwrap_or_default().to_owned();
    let id = app(world).installed[&owner];
    let payload = serde_json::json!({
        "ref": format!("refs/heads/{branch}"), "after": commit, "deleted": false,
        "repository": { "full_name": repo }, "installation": { "id": id },
    });
    deliver_event(world, "push", payload, WEBHOOK_SECRET).await;
}

#[when(regex = r#"^the App delivers the deletion of branch "([^"]+)" to (\S+)$"#)]
async fn the_app_deletes_a_branch(world: &mut Weft, branch: String, repo: String) {
    let id = app(world).installed[repo.split('/').next().unwrap_or_default()];
    let payload = serde_json::json!({
        "ref": format!("refs/heads/{branch}"), "after": "0".repeat(40), "deleted": true,
        "repository": { "full_name": repo }, "installation": { "id": id },
    });
    deliver_event(world, "push", payload, WEBHOOK_SECRET).await;
}

#[then(
    regex = r#"^that comment was written with a token GitHub gave for "([^"]+)" alone, to write its pull requests$"#
)]
async fn written_with_a_comment_token(world: &mut Weft, repo: String) {
    let repo = RepoRef::parse(&repo).unwrap();
    let pulls = world.pull_requests.clone().expect("the control plane is not running");
    let ours: Vec<(String, String)> =
        pulls.comments_by(7).into_iter().filter(|(_, text)| text.contains("<!-- weft:preview")).collect();
    let authors: Vec<&str> = ours.iter().map(|(who, _)| who.as_str()).collect();
    assert_eq!(authors, [FakeGitHubApp::comment_token_for(&repo)], "{ours:#?}");
    let app = app(world);
    let id = app.installed[repo.owner()];
    let given = app.github.comment_tokens_given();
    assert!(!given.is_empty() && given.iter().all(|g| *g == (id, repo.clone())), "{given:?}");
    assert!(
        app.github.tokens_given().is_empty(),
        "no token that reads its contents: {:?}",
        app.github.tokens_given()
    );
}

/// The team a scenario's project `name` is in, when a GitHub App scenario made it.
pub(crate) fn team_of_project(world: &Weft, name: &str) -> Option<TeamId> {
    world.github_app.as_ref()?.projects.get(name).map(|(team, _)| team.clone())
}

#[when(regex = r#"^the App delivers that it was uninstalled from "([^"]+)"$"#)]
async fn the_app_is_uninstalled(world: &mut Weft, account: String) {
    let app = app(world);
    let id = app.installed[&account];
    app.github.uninstall(id);
    let payload = serde_json::json!({ "action": "deleted", "installation": { "id": id } });
    deliver_event(world, "installation", payload, WEBHOOK_SECRET).await;
    assert_eq!(world.delivery.as_ref().map(|(status, _)| *status), Some(202), "{:?}", world.delivery);
}

#[given(regex = r#"^the default branch of "([^"]+)" on GitHub is "([^"]+)"$"#)]
fn the_default_branch_is(world: &mut Weft, repo: String, branch: String) {
    app(world).github.name_default_branch(&repo, &branch);
}

#[when(regex = r"^(\S+) runs `(weft projects create [^`]+)`$")]
async fn creates_as(world: &mut Weft, login: String, command: String) {
    let (_, token) = member(world, &login).await;
    world.last = Some(weft(world, &command, &token).await);
}

#[given(expr = "the App is subscribed to the events {string}")]
fn the_app_is_subscribed(world: &mut Weft, events: String) {
    app(world).github.subscribe(&events.split(", ").collect::<Vec<_>>());
}

#[given("GitHub refuses the App's key when asked for the App's events")]
fn github_refuses_the_key(world: &mut Weft) {
    let why = "GitHub refused the App's own key".to_owned();
    app(world).github.withhold_events(GitHubError::Unavailable(why));
}

#[given("GitHub does not answer when asked for the App's events")]
fn github_does_not_answer(world: &mut Weft) {
    app(world).github.withhold_events(GitHubError::Unavailable("timeout: global".to_owned()));
}

#[when("the control plane checks which events the App is sent")]
async fn checks_the_events(world: &mut Weft) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let said = weft_control_plane::github_events::pass(state).await;
    app(world).said = said.map(|said| said.unwrap_or_else(|to_see_to| to_see_to));
}

#[then(expr = "the line for its log is {string}")]
fn the_line_is(world: &mut Weft, line: String) {
    assert_eq!(app(world).said.as_deref(), Some(line.as_str()));
}
