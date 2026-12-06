use std::collections::BTreeSet;

use weft_adapter_fakes::{FakeGitHubApp, MemoryInstallations};
use weft_domain::{AccountKind, GitHubLogin};
use weft_testkit::block_on;

use super::*;

fn person(login: &str, admin_of: &[&str]) -> GitHubUser {
    let admin_of: BTreeSet<String> = admin_of.iter().map(|o| (*o).to_owned()).collect();
    GitHubUser {
        id: 1,
        login: GitHubLogin::parse(login).unwrap(),
        name: None,
        orgs: admin_of.clone(),
        teams: BTreeSet::new(),
        admin_of,
        created_at: None,
    }
}

fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

fn repo(name: &str) -> RepoRef {
    RepoRef::parse(name).unwrap()
}

fn github() -> FakeGitHubApp {
    let app = FakeGitHubApp::default();
    app.install(7, "acme", AccountKind::Organization, &[("acme/shop", false), ("acme/secret", true)]);
    app.install(9, "octocat", AccountKind::User, &[("octocat/blog", true)]);
    app
}

#[test]
fn an_admin_links_the_organisations_installation_to_their_team() {
    let (app, installations) = (github(), MemoryInstallations::default());
    let apps = GitHubApps { app: &app, installations: &installations };
    let octocat = person("octocat", &["acme"]);
    assert_eq!(block_on(apps.link(&octocat, &team("team_a"), 7)), Ok(Linked::Now));
    assert_eq!(block_on(apps.link(&octocat, &team("team_a"), 9)), Ok(Linked::Now));
    let listed = block_on(apps.repositories(&team("team_a"))).unwrap();
    let names: Vec<String> = listed.repositories.iter().map(|r| r.repo.to_string()).collect();
    assert_eq!(names, ["acme/secret", "acme/shop", "octocat/blog"]);
    assert!(listed.install_url.contains("/installations/new"));
}

#[test]
fn a_member_who_is_not_an_admin_links_nothing() {
    let (app, installations) = (github(), MemoryInstallations::default());
    let apps = GitHubApps { app: &app, installations: &installations };
    let refused = block_on(apps.link(&person("hubot", &[]), &team("team_b"), 7));
    assert_eq!(refused, Err(AppError::Refused(LinkRefused::NotAnAdmin { account: "acme".to_owned() })));
    assert_eq!(block_on(apps.team_of(7)), Ok(None));
}

#[test]
fn a_second_team_never_takes_an_installation() {
    let (app, installations) = (github(), MemoryInstallations::default());
    let apps = GitHubApps { app: &app, installations: &installations };
    block_on(apps.link(&person("octocat", &["acme"]), &team("team_a"), 7)).unwrap();
    let refused = block_on(apps.link(&person("monalisa", &["acme"]), &team("team_b"), 7));
    assert!(matches!(refused, Err(AppError::Refused(LinkRefused::TakenByAnotherTeam { .. }))), "{refused:?}");
    assert_eq!(block_on(apps.team_of(7)), Ok(Some(team("team_a"))));
    assert!(block_on(apps.repositories(&team("team_b"))).unwrap().repositories.is_empty());
}

#[test]
fn a_build_gets_a_token_from_its_own_teams_installation_alone() {
    let (app, installations) = (github(), MemoryInstallations::default());
    let apps = GitHubApps { app: &app, installations: &installations };
    block_on(apps.link(&person("octocat", &["acme"]), &team("team_a"), 7)).unwrap();
    let token = block_on(apps.token_for(&team("team_a"), &repo("acme/secret"))).unwrap();
    assert!(token.is_some_and(|t| t.reveal() == "ghs_fake_acme_secret"));
    assert_eq!(block_on(apps.token_for(&team("team_b"), &repo("acme/secret"))), Ok(None));
    assert_eq!(block_on(apps.token_for(&team("team_a"), &repo("globex/secret"))), Ok(None));
    assert_eq!(app.tokens_given(), [(7, repo("acme/secret"))]);
}

#[test]
fn a_pull_request_is_commented_with_a_token_from_its_own_teams_installation_alone() {
    let (app, installations) = (github(), MemoryInstallations::default());
    let apps = GitHubApps { app: &app, installations: &installations };
    block_on(apps.link(&person("octocat", &["acme"]), &team("team_a"), 7)).unwrap();
    let token = block_on(apps.comment_token_for(&team("team_a"), &repo("acme/secret"))).unwrap();
    assert!(token.is_some_and(|t| t.reveal() == "ghs_fake_comments_acme_secret"));
    assert_eq!(block_on(apps.comment_token_for(&team("team_b"), &repo("acme/secret"))), Ok(None));
    assert_eq!(block_on(apps.comment_token_for(&team("team_a"), &repo("globex/secret"))), Ok(None));
    assert_eq!(app.comment_tokens_given(), [(7, repo("acme/secret"))]);
    assert!(app.tokens_given().is_empty(), "no token that reads contents");
}

#[test]
fn a_repository_the_installation_does_not_cover_gets_no_token_and_says_why() {
    let (app, installations) = (github(), MemoryInstallations::default());
    let apps = GitHubApps { app: &app, installations: &installations };
    block_on(apps.link(&person("octocat", &["acme"]), &team("team_a"), 7)).unwrap();
    let answer = block_on(apps.token_for(&team("team_a"), &repo("acme/wiki")));
    assert!(matches!(answer, Err(AppError::GitHub(GitHubError::Refused(_)))), "{answer:?}");
}

#[test]
fn an_uninstalled_app_is_forgotten() {
    let (app, installations) = (github(), MemoryInstallations::default());
    let apps = GitHubApps { app: &app, installations: &installations };
    block_on(apps.link(&person("octocat", &["acme"]), &team("team_a"), 7)).unwrap();
    assert_eq!(block_on(apps.uninstalled(7)), Ok(true));
    assert_eq!(block_on(apps.uninstalled(7)), Ok(false));
    assert_eq!(block_on(apps.token_for(&team("team_a"), &repo("acme/secret"))), Ok(None));
}

#[test]
fn names_a_repositorys_default_branch_only_from_the_teams_own_installation() {
    let (app, installations) = (github(), MemoryInstallations::default());
    app.name_default_branch("acme/secret", "trunk");
    app.name_default_branch("octocat/blog", "--upload-pack=x");
    let apps = GitHubApps { app: &app, installations: &installations };
    block_on(apps.link(&person("octocat", &["acme"]), &team("team_a"), 7)).unwrap();
    block_on(apps.link(&person("octocat", &[]), &team("team_a"), 9)).unwrap();
    let named =
        |team_id: &str, name: &str| block_on(apps.default_branch(&team(team_id), &repo(name))).unwrap();
    assert_eq!(named("team_a", "acme/secret").as_deref(), Some("trunk"));
    assert_eq!(named("team_a", "acme/shop").as_deref(), Some("main"));
    assert_eq!(named("team_b", "acme/secret"), None, "another team's installation says nothing to it");
    assert_eq!(named("team_a", "globex/site"), None, "no installation covers it");
    assert_eq!(named("team_a", "octocat/blog"), None, "a name git would read as an option is not taken");
}
