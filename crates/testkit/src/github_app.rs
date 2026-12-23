//! The `GitHubApp` contract: `weft_testkit::github_app_contract!((app, guard))`, where `app` can also install
//! itself on an account (`AppHost`), as a test sets up GitHub. A token reads one repository the installation
//! covers, and nothing it does not (decision 0045); another writes one repository's pull requests (decision 0092).
//! The events are exactly those the App is subscribed to.

use weft_domain::{AccountKind, InstallationAccount, RepoRef};
use weft_ports::{GitHubApp, GitHubError, InstalledRepo};

/// GitHub as a test sets it up: the App installed on an account, on some of its repositories.
pub trait AppHost: GitHubApp {
    /// Installs the App as installation `id` on `account`, covering `repos` (`(full name, private)`).
    fn install(&self, id: u64, account: &str, kind: AccountKind, repos: &[(&str, bool)]);
    /// Names `repo`'s default branch; every repository's is `main`, as GitHub makes them, until then.
    fn name_default_branch(&self, repo: &str, branch: &str);
    /// Subscribes the App to exactly `events`, in its settings.
    fn subscribe(&self, events: &[&str]);
}

fn repo(name: &str) -> RepoRef {
    RepoRef::parse(name).unwrap()
}

pub async fn says_which_account_an_installation_is_on(app: &impl AppHost) {
    app.install(7, "Acme", AccountKind::Organization, &[("acme/shop", false)]);
    app.install(9, "octocat", AccountKind::User, &[]);
    let acme = InstallationAccount { login: "acme".to_owned(), kind: AccountKind::Organization };
    assert_eq!(app.account(7).await.unwrap(), acme);
    assert_eq!(app.account(9).await.unwrap().kind, AccountKind::User);
    assert!(
        matches!(app.account(404).await, Err(GitHubError::Refused(_))),
        "an installation GitHub does not know"
    );
}

pub async fn lists_the_repositories_an_installation_covers(app: &impl AppHost) {
    app.install(7, "acme", AccountKind::Organization, &[("acme/shop", false), ("acme/secret", true)]);
    let mut repos = app.repositories(7).await.unwrap();
    repos.sort_by_key(|a| a.repo.to_string());
    assert_eq!(
        repos,
        [
            InstalledRepo {
                repo: repo("acme/secret"),
                private: true,
                default_branch: Some("main".to_owned())
            },
            InstalledRepo {
                repo: repo("acme/shop"),
                private: false,
                default_branch: Some("main".to_owned())
            }
        ]
    );
}

pub async fn says_each_repositorys_default_branch(app: &impl AppHost) {
    app.install(7, "acme", AccountKind::Organization, &[("acme/shop", false), ("acme/legacy", true)]);
    app.name_default_branch("acme/legacy", "master");
    let repos = app.repositories(7).await.unwrap();
    let branch =
        |name: &str| repos.iter().find(|r| r.repo == repo(name)).and_then(|r| r.default_branch.clone());
    assert_eq!(branch("acme/legacy").as_deref(), Some("master"));
    assert_eq!(branch("acme/shop").as_deref(), Some("main"));
}

pub async fn gives_a_token_for_a_covered_repository(app: &impl AppHost) {
    app.install(7, "acme", AccountKind::Organization, &[("acme/secret", true)]);
    let token = app.repo_token(7, &repo("acme/secret")).await.unwrap();
    assert!(!token.reveal().is_empty());
    assert!(token.expires_at.as_millis() > 0);
}

pub async fn refuses_a_token_for_a_repository_it_does_not_cover(app: &impl AppHost) {
    app.install(7, "acme", AccountKind::Organization, &[("acme/shop", false)]);
    app.install(8, "globex", AccountKind::Organization, &[("globex/secret", true)]);
    assert!(matches!(app.repo_token(7, &repo("acme/secret")).await, Err(GitHubError::Refused(_))));
    assert!(matches!(app.repo_token(7, &repo("globex/secret")).await, Err(GitHubError::Refused(_))));
    assert!(matches!(app.repo_token(404, &repo("acme/shop")).await, Err(GitHubError::Refused(_))));
}

pub async fn gives_a_token_that_writes_the_pull_requests_of_a_covered_repository_alone(app: &impl AppHost) {
    app.install(7, "acme", AccountKind::Organization, &[("acme/shop", false)]);
    app.install(8, "globex", AccountKind::Organization, &[("globex/shop", true)]);
    let token = app.comment_token(7, &repo("acme/shop")).await.unwrap();
    assert!(!token.reveal().is_empty());
    assert!(token.expires_at.as_millis() > 0);
    assert!(matches!(app.comment_token(7, &repo("acme/secret")).await, Err(GitHubError::Refused(_))));
    assert!(matches!(app.comment_token(7, &repo("globex/shop")).await, Err(GitHubError::Refused(_))));
    assert!(matches!(app.comment_token(404, &repo("acme/shop")).await, Err(GitHubError::Refused(_))));
}

pub async fn says_exactly_the_events_the_app_is_subscribed_to(app: &impl AppHost) {
    for subscribed in [&["push", "pull_request"][..], &["issues", "push"], &[]] {
        app.subscribe(subscribed);
        let events = app.events().await.unwrap();
        assert_eq!(events, subscribed.iter().map(|event| (*event).to_owned()).collect());
    }
}

#[macro_export]
macro_rules! github_app_contract {
    (async $make:expr, $run:path) => {
        mod github_app_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(github_app; async $make, $run;
                says_which_account_an_installation_is_on, lists_the_repositories_an_installation_covers,
                says_each_repositorys_default_branch, gives_a_token_for_a_covered_repository, refuses_a_token_for_a_repository_it_does_not_cover,
                gives_a_token_that_writes_the_pull_requests_of_a_covered_repository_alone,
                says_exactly_the_events_the_app_is_subscribed_to);
        }
    };
    ($make:expr) => {
        mod github_app_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(github_app; sync $make;
                says_which_account_an_installation_is_on, lists_the_repositories_an_installation_covers,
                says_each_repositorys_default_branch, gives_a_token_for_a_covered_repository, refuses_a_token_for_a_repository_it_does_not_cover,
                gives_a_token_that_writes_the_pull_requests_of_a_covered_repository_alone,
                says_exactly_the_events_the_app_is_subscribed_to);
        }
    };
}
