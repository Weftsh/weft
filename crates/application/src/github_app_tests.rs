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

/// GitHub with acme's App installed as 7, uninstalled without Weft being told, and installed again as 12, both linked
/// to team_a.
fn installed_again() -> (FakeGitHubApp, MemoryInstallations) {
    let (app, installations) = (github(), MemoryInstallations::default());
    app.install(12, "acme", AccountKind::Organization, &[("acme/shop", false), ("acme/secret", true)]);
    app.name_default_branch("acme/secret", "trunk");
    let apps = GitHubApps { app: &app, installations: &installations };
    for id in [7, 12] {
        block_on(apps.link(&person("octocat", &["acme"]), &team("team_a"), id)).unwrap();
    }
    app.uninstall(7);
    (app, installations)
}

/// What a build's token, a comment's token and the default branch of `name` come to for team_a, each asked on its own.
fn all_three(
    app: &FakeGitHubApp,
    installations: &MemoryInstallations,
    name: &str,
) -> [Result<Option<String>, AppError>; 3] {
    let apps = GitHubApps { app, installations };
    let (team, repo) = (team("team_a"), repo(name));
    let words = |token: Option<RepoToken>| token.map(|t| t.reveal().to_owned());
    [
        block_on(apps.token_for(&team, &repo)).map(words),
        block_on(apps.comment_token_for(&team, &repo)).map(words),
        block_on(apps.default_branch(&team, &repo)),
    ]
}

fn found(words: &str) -> Result<Option<String>, AppError> {
    Ok(Some(words.to_owned()))
}

#[test]
fn an_older_installation_github_no_longer_knows_hides_nothing_of_the_newer_one() {
    let (app, installations) = installed_again();
    let expected = [found("ghs_fake_acme_secret"), found("ghs_fake_comments_acme_secret"), found("trunk")];
    assert_eq!(all_three(&app, &installations, "acme/secret"), expected);
    assert_eq!(app.tokens_given(), [(12, repo("acme/secret"))]);
    assert_eq!(app.comment_tokens_given(), [(12, repo("acme/secret"))]);
}

#[test]
fn a_newer_installation_github_no_longer_knows_hides_nothing_of_the_older_one() {
    let (app, installations) = installed_again();
    app.install(7, "acme", AccountKind::Organization, &[("acme/secret", true)]);
    app.uninstall(12);
    let expected = [found("ghs_fake_acme_secret"), found("ghs_fake_comments_acme_secret"), found("trunk")];
    assert_eq!(all_three(&app, &installations, "acme/secret"), expected);
}

#[test]
fn when_every_installation_refuses_the_newest_ones_words_are_kept() {
    let (app, installations) = installed_again();
    let refused = |why: &str| Err(AppError::GitHub(GitHubError::Refused(why.to_owned())));
    let [build, comment, branch] = all_three(&app, &installations, "acme/wiki");
    assert_eq!(build, refused("installation 12 does not cover acme/wiki"));
    assert_eq!(comment, build);
    assert_eq!(branch, Ok(None), "the newest answered, and does not cover it");
    app.uninstall(12);
    let gone = || refused("GitHub has no installation 12 of the App");
    assert_eq!(all_three(&app, &installations, "acme/secret"), [gone(), gone(), gone()]);
}

#[test]
fn github_not_answering_ends_the_asking_at_once() {
    let (app, installations) = installed_again();
    app.install(7, "acme", AccountKind::Organization, &[("acme/secret", true)]);
    app.silence(12);
    let silent =
        || Err(AppError::GitHub(GitHubError::Unavailable("no answer about installation 12".to_owned())));
    assert_eq!(all_three(&app, &installations, "acme/secret"), [silent(), silent(), silent()]);
    assert!(
        app.tokens_given().is_empty() && app.comment_tokens_given().is_empty(),
        "the older one was asked"
    );
}

#[test]
fn only_the_teams_own_installations_on_the_repositorys_account_are_asked() {
    let (app, installations) = installed_again();
    app.uninstall(12);
    app.install(20, "acme", AccountKind::Organization, &[("acme/secret", true)]);
    let apps = GitHubApps { app: &app, installations: &installations };
    block_on(apps.link(&person("monalisa", &["acme"]), &team("team_b"), 20)).unwrap();
    block_on(apps.link(&person("octocat", &[]), &team("team_a"), 9)).unwrap();
    // Whoever asks either of these hears nothing, instead of the refusal.
    app.silence(20);
    app.silence(9);
    for answer in all_three(&app, &installations, "acme/secret") {
        assert!(matches!(answer, Err(AppError::GitHub(GitHubError::Refused(_)))), "{answer:?}");
    }
}
