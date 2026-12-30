//! What `app_key.get` says of each project of a team and `marketplace.list` of its services, for each way a production's
//! key and a service can stand, beside another team whose projects and services have the same names.

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::Router;
use axum::http::Method;
use serde_json::{Value, json};
use weft_adapter_fakes::MemoryResolver;
use weft_application::marketplace::password_context;
use weft_domain::marketplace::{
    BackupKey, MarketplaceBackupConfig, MarketplaceName, MarketplaceService, NewWork, ServiceChange,
};
use weft_domain::{
    BackupId, BucketPlace, BuildEnd, ProjectId, RevisionId, RevisionStatus, ServiceId, ServiceWorkId, TeamId,
    Timestamp,
};
use weft_ports::{AppKeyStore, DeploymentStore, MarketplaceStore};
use weft_testkit::marketplace_store::service;

use super::project_list_teams_tests::plane;
use super::server_list_teams_tests::NOW;
use super::tests::{call, state};
use crate::state::{AppState, Stores};

/// What `octocat`'s team is told where it is alone, a call a line with its status and its answer. `WEFT_WRITE=1` writes it.
const OCTOCATS: &str = include_str!("settings_and_market_teams_tests.txt");

/// What no answer may hold: a service's password and the key of the bucket its backups go to.
const PASSWORD: &str = "pw-of-a-service";
const ACCESS_KEY: &str = "AKIAEXAMPLE";

/// The projects, by how the key of each one's production stands; `mine-<login>` is a name only this team has.
const PROJECTS: [&str; 7] = ["fresh", "rotated", "again", "preview", "building", "nothing", "Not-A-Name"];

/// A team with these projects and services:
/// - `fresh`, live, its key never rotated; `rotated`, live with the key from before; `again`, live since with the new one;
/// - `preview`, whose production is a preview itself, as before decision 0248, with a rotated key;
/// - `building` and `mine-<login>`, with no production;
/// - `shop-db`, running, linked to `fresh` in both environments and to `rotated`, with backups;
/// - `cache`, on its way; `failed-db`, that did not start; `old-db`, whose restore never said it ended.
pub(super) struct Kept<'a, S: Stores> {
    state: &'a AppState<S>,
    app: &'a Router,
    login: &'a str,
    id: TeamId,
    token: String,
}

impl<'a, S: Stores> Kept<'a, S> {
    pub(super) async fn of(
        (state, app, _): &'a (AppState<S>, Router, Arc<MemoryResolver>),
        login: &'a str,
    ) -> Self {
        let id = TeamId::parse(&format!("team_{login}")).unwrap();
        let (member, _) = state.accounts().add_member(&id, login).await.unwrap();
        let account = weft_testkit::github_account(&member);
        let token = state.accounts().issue_token(&id, &account).await.unwrap().token;
        let team = Self { state, app, login, id, token };
        team.has_projects().await;
        team.has_services().await;
        team
    }

    async fn ask(&self, method: Method, path: &str, body: Value) -> Value {
        let path = format!("/v1/{path}");
        let (status, said) = call(self.app, method, &path, Some(body), Some(&self.token)).await;
        assert!(status.is_success(), "{path}: {said}");
        said
    }

    async fn has_projects(&self) {
        let fresh = self.project("fresh").await;
        let rotated = self.project("rotated").await;
        let again = self.project("again").await;
        let preview = self.project("preview").await;
        self.project("building").await;
        self.project(&format!("mine-{}", self.login)).await;
        self.deploys("building", "main").await;

        let keys = self.state.production_keys();
        for (name, project) in [("fresh", &fresh), ("rotated", &rotated), ("again", &again)] {
            let live = self.live(name, project, "main").await;
            assert_eq!(keys.store.give(project, &live, 0).await.unwrap(), 0);
        }
        for project in [&rotated, &again, &preview] {
            assert_eq!(keys.rotate(project, self.login).await.unwrap().generation, 1);
        }
        let live = self.live("again", &again, "main").await;
        assert_eq!(keys.store.give(&again, &live, 1).await.unwrap(), 1);
        self.serves_a_preview(&preview).await;
    }

    /// Points the production of `preview`, its key rotated, at a preview itself, as promoting it did before decision 0248.
    async fn serves_a_preview(&self, preview: &ProjectId) {
        let shown = self.live("preview", preview, "feature/login").await;
        // Whatever is recorded for it.
        assert_eq!(self.state.production_keys.give(preview, &shown, 1).await.unwrap(), 1);
        let mut alias = self.state.deployments.alias(preview).await.unwrap();
        let read = alias.version();
        alias.promote(&shown, RevisionStatus::Ready, read).unwrap();
        self.state.deployments.save_alias(preview, &alias, read).await.unwrap();
    }

    async fn project(&self, name: &str) -> ProjectId {
        let made = self.ask(Method::POST, "projects", json!({"name": name, "repo": "acme/app"})).await;
        ProjectId::parse(made["id"].as_str().unwrap()).unwrap()
    }

    async fn deploys(&self, name: &str, branch: &str) -> RevisionId {
        let path = format!("projects/{name}/deployments");
        let started = self.ask(Method::POST, &path, json!({"branch": branch})).await;
        RevisionId::parse(started["id"].as_str().unwrap()).unwrap()
    }

    async fn live(&self, name: &str, project: &ProjectId, branch: &str) -> RevisionId {
        let (revision, built) = (self.deploys(name, branch).await, BuildEnd::Ready);
        self.state.deployments().finish(project, &revision, built, Vec::new(), None, None).await.unwrap();
        revision
    }

    async fn has_services(&self) {
        let services = &*self.state.marketplace;
        for name in ["shop-db", "cache", "failed-db", "old-db"] {
            services.create(self.service(name)).await.unwrap();
        }
        let server = weft_domain::ServerId::parse(&format!("srv_{}", self.login)).unwrap();
        for (name, port) in [("shop-db", 5432), ("old-db", 5433)] {
            let (service, started) = (self.service(name).id, ServiceChange::Started { port });
            services.change(&self.id, &service, &server, started).await.unwrap().unwrap();
        }
        let failed = ServiceChange::Failed(format!("no room for {}", self.login));
        let service = self.service("failed-db").id;
        services.change(&self.id, &service, &server, failed).await.unwrap().unwrap();
        let (work, backup) = (format!("wrk_{}", self.login), format!("bak_{}", self.login));
        let (work, backup) = (ServiceWorkId::parse(&work).unwrap(), BackupId::parse(&backup).unwrap());
        let (restore, long_ago) = (NewWork::Restore(backup), Timestamp::from_millis(1));
        services.begin(&self.id, &called("old-db"), work, restore, long_ago).await.unwrap().unwrap();
        for (project, environment) in [("fresh", "both"), ("rotated", "production")] {
            let path = format!("marketplace/services/shop-db/links/{project}");
            let link = json!({"environment": environment, "no_redeploy": true});
            self.ask(Method::PUT, &path, link).await;
        }
        let backups = MarketplaceBackupConfig {
            service: self.service("shop-db").id,
            team: self.id.clone(),
            place: BucketPlace::parse("https://s3.example.com", "auto", "backups", None).unwrap(),
            key: BackupKey::Own { access_key: ACCESS_KEY.to_owned(), sealed_secret: b"sealed".to_vec() },
            schedule: None,
            connected_at: NOW,
        };
        services.set_backup_config(backups).await.unwrap();
    }

    fn service(&self, name: &str) -> MarketplaceService {
        let id = format!("svc_{}_{}", self.login, name.replace('-', "_"));
        let context = password_context(&ServiceId::parse(&id).unwrap());
        let sealed_password = self.state.sealer.seal(PASSWORD, &context);
        MarketplaceService { sealed_password, ..service(self.id.as_str(), name, &id) }
    }

    /// What the team is told, a call a line: of the key of each project, of one it has none of, of the other team's, and
    /// of its services.
    pub(super) async fn told(&self) -> String {
        let other = if self.login == "octocat" { "hubot" } else { "octocat" };
        let mine = [self.login, other].map(|login| format!("mine-{login}"));
        let projects = PROJECTS.into_iter().chain(mine.iter().map(String::as_str));
        let mut paths: Vec<String> = projects.map(|name| format!("projects/{name}/app-key")).collect();
        paths.push("marketplace/services".to_owned());
        let mut told = String::new();
        for path in paths {
            let (status, answer) =
                call(self.app, Method::GET, &format!("/v1/{path}"), None, Some(&self.token)).await;
            told.push_str(&format!("{path} {} {answer}\n", status.as_u16()));
        }
        for secret in [PASSWORD, ACCESS_KEY, "sealed", "wak1.", "wak2."] {
            assert!(!told.contains(secret), "{secret}: {told}");
        }
        told
    }
}

fn called(name: &str) -> MarketplaceName {
    MarketplaceName::parse(name).unwrap()
}

/// The JSON of the line of `told` for `path`.
fn line(told: &str, path: &str) -> Value {
    let of_it = |line: &str| Some(line.strip_prefix(path)?.strip_prefix(" 200 ")?.to_owned());
    let found = told.lines().find_map(of_it).unwrap_or_else(|| panic!("no {path}: {told}"));
    serde_json::from_str(&found).unwrap()
}

#[tokio::test]
async fn each_key_and_service_is_shown_the_same_beside_a_team_whose_projects_and_services_have_the_same_names()
 {
    let plane = plane(state());
    let octocat = Kept::of(&plane, "octocat").await;
    let alone = octocat.told().await;
    if std::env::var_os("WEFT_WRITE").is_some() {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/src/http/settings_and_market_teams_tests.txt");
        std::fs::write(file, &alone).unwrap();
        return;
    }
    assert_eq!(alone, OCTOCATS);
    let hubot = Kept::of(&plane, "hubot").await;
    assert_eq!(octocat.told().await, alone, "beside another team");
    let theirs = hubot.told().await;
    assert!(!theirs.replace("mine-octocat", "").contains("octocat"), "{theirs}");

    // What the lines say, for who reads this and not them.
    let refused: BTreeSet<&str> = alone
        .lines()
        .filter(|line| line.contains(" 404 "))
        .filter_map(|line| line.split('/').nth(1))
        .collect();
    assert_eq!(refused, ["Not-A-Name", "mine-hubot", "nothing"].into(), "another team's is not found");
    let holds = |name: &str| {
        let key = line(&alone, &format!("projects/{name}/app-key"));
        (key["production_holds_it"].clone(), key["production_serves_preview"].is_string())
    };
    for (name, held) in [
        ("fresh", json!(true)),
        ("rotated", json!(false)),
        ("again", json!(true)),
        ("building", Value::Null),
        ("mine-octocat", Value::Null),
    ] {
        assert_eq!(holds(name), (held, false), "{name}");
    }
    assert_eq!(holds("preview"), (json!(false), true));
    let services = line(&alone, "marketplace/services");
    let said: Vec<_> = services.as_array().unwrap().iter().map(|s| (&s["name"], &s["status"])).collect();
    let [cache, failed, old, shop] =
        [("cache", "provisioning"), ("failed-db", "failed"), ("old-db", "failed"), ("shop-db", "running")]
            .map(|(name, status)| (json!(name), json!(status)));
    let expected = [&cache, &failed, &old, &shop].map(|(name, status)| (name, status));
    assert_eq!(said, expected);
    assert_eq!(services[3]["projects"], json!(["fresh", "rotated"]));
    let backed: Vec<_> = services.as_array().unwrap().iter().map(|s| &s["has_backup_config"]).collect();
    assert_eq!(backed, [false, false, false, true]);
}

#[tokio::test]
async fn a_team_with_no_services_is_shown_none() {
    let plane = plane(state());
    Kept::of(&plane, "hubot").await;
    let id = TeamId::parse("team_octocat").unwrap();
    let (member, _) = plane.0.accounts().add_member(&id, "octocat").await.unwrap();
    let account = weft_testkit::github_account(&member);
    let token = plane.0.accounts().issue_token(&id, &account).await.unwrap().token;
    let (status, said) = call(&plane.1, Method::GET, "/v1/marketplace/services", None, Some(&token)).await;
    assert_eq!((status.as_u16(), said), (200, json!([])));
}
