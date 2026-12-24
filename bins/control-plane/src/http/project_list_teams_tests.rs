//! What `projects.list` says to each who may ask, of a team with a row of every kind the list is made of, beside another
//! team that has the same.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_fakes::{ManualClock, MemoryCertificates, MemoryResolver};
use weft_domain::abuse::{Takedown, TakenDownBy};
use weft_domain::{BuildEnd, Caller, EnvTarget, GitHubLogin, ProjectId, Readable, Resolved, RevisionId};
use weft_ports::{AbuseStore, JobQueue};

use super::router;
use super::server_list_teams_tests::{NOW, Team};
use super::tests::{call, state};
use crate::domain_checks::DomainChecking;
use crate::state::{AppState, Stores};

/// `state` at `NOW`, checking custom domains against what the resolver is told to answer.
pub(super) fn plane<S: Stores>(mut state: AppState<S>) -> (AppState<S>, Router, Arc<MemoryResolver>) {
    state.clock = Arc::new(ManualClock::at(NOW.as_millis()));
    let resolver = Arc::new(MemoryResolver::default());
    let checks = DomainChecking::new(Arc::clone(&resolver), MemoryCertificates::default(), false);
    let state = state.with_domain_checks(checks);
    (state.clone(), router(state), resolver)
}

/// A team as `servers.list` is tried with (`Team::of`), whose projects were deployed:
/// - `shop` is live at a domain of its own, and a newer deploy of it waits for `home`, which builds `blog`;
/// - `docs`, of which nothing is routed, is booked to move to `next`, and its deploy waits there behind `wiki`;
/// - `wiki` is taken down as `next` builds it;
/// - `later` was never deployed, and its domain leads elsewhere.
pub(super) struct Deployed<'a, S: Stores> {
    pub(super) team: Team<'a, S>,
    pub(super) app: &'a Router,
    pub(super) shop: ProjectId,
}

impl<'a, S: Stores> Deployed<'a, S> {
    pub(super) async fn of(plane: &'a (AppState<S>, Router, Arc<MemoryResolver>), login: &'a str) -> Self {
        Self::with_names(plane, login, login).await
    }

    /// The same, with projects whose names begin with `prefix`, which may be another team's.
    pub(super) async fn with_names(
        (state, app, resolver): &'a (AppState<S>, Router, Arc<MemoryResolver>),
        login: &'a str,
        prefix: &'a str,
    ) -> Self {
        let team = Team::with_names(state, app, login, prefix).await;
        let id = async |name: &str| state.projects().get(&team.id, &team.called(name)).await.unwrap().id;
        let (shop, blog, wiki) = (id("shop").await, id("blog").await, team.project(app, "wiki").await);
        team.project(app, "later").await;
        team.place(&wiki, EnvTarget::Production, "next").await;
        let deployed = Self { team, app, shop };

        let live = deployed.deploys("shop").await;
        let (deployments, built) = (state.deployments(), BuildEnd::Ready);
        deployments.finish(&deployed.shop, &live, built, Vec::new(), None, None).await.unwrap();
        for (project, server) in [("blog", "home"), ("wiki", "next")] {
            deployed.deploys(project).await;
            let of = if project == "blog" { &blog } else { &wiki };
            deployed.builds(of, server).await;
        }
        for project in ["docs", "shop"] {
            deployed.deploys(project).await;
        }

        let shown = deployed.ask(Method::GET, &deployed.path("shop"), None).await;
        let host = shown["url"].as_str().unwrap().trim_start_matches("https://").to_owned();
        let domain = format!("www.{login}-shop.example");
        resolver.answer(&domain, Resolved { aliases: vec![host], addresses: Vec::new() });
        for (project, domain) in [("shop", domain), ("later", format!("www.{login}-later.example"))] {
            let path = format!("{}/domains", deployed.path(project));
            deployed.ask(Method::POST, &path, Some(json!({"domain": domain}))).await;
        }
        let (by, reason) = (TakenDownBy::Operator, format!("Phishing for {login}"));
        state.reports.take_down(&Takedown { project: wiki, by, reason, at: NOW }).await.unwrap();
        deployed
    }

    pub(super) fn path(&self, project: &str) -> String {
        format!("projects/{}", self.team.called(project))
    }

    pub(super) async fn ask(&self, method: Method, path: &str, body: Option<Value>) -> Value {
        let path = format!("/v1/{path}");
        let (status, said) = call(self.app, method, &path, body, Some(&self.team.token)).await;
        assert!(status.is_success(), "{path}: {said}");
        said
    }

    pub(super) async fn deploys(&self, project: &str) -> RevisionId {
        let path = format!("{}/deployments", self.path(project));
        let started = self.ask(Method::POST, &path, None).await;
        RevisionId::parse(started["id"].as_str().unwrap()).unwrap()
    }

    /// `server` takes the build of `project` that waits.
    async fn builds(&self, project: &ProjectId, server: &str) {
        let (server, lease) = (self.team.server(server), Duration::from_secs(60));
        let of = std::slice::from_ref(project);
        let taken = self.team.state.jobs.claim(&server, of, NOW, lease, &|_| true).await.unwrap();
        assert!(taken.is_some());
    }

    /// What the list says to a person of the team, `shop` to an agent whose token reaches it, which is refused the list,
    /// and the list to a client let in to read `shop` alone.
    pub(super) async fn told(&self) -> [Value; 3] {
        let Team { state, login, id, token, .. } = &self.team;
        let scoped = json!({"name": "claude", "project": self.team.called("shop"), "reach": "previews"});
        let (status, agent) = call(self.app, Method::POST, "/v1/tokens", Some(scoped), Some(token)).await;
        assert_eq!(status, StatusCode::CREATED, "{agent}");
        let agent = agent["token"].as_str().unwrap();
        let (refused, _) = call(self.app, Method::GET, "/v1/projects", None, Some(agent)).await;
        assert_eq!(refused, StatusCode::FORBIDDEN);
        let shop = format!("/v1/{}", self.path("shop"));
        let (_, to_the_agent) = call(self.app, Method::GET, &shop, None, Some(agent)).await;
        let caller = Caller::Reader {
            id: "tok_1".to_owned(),
            client: "Claude".to_owned(),
            of: GitHubLogin::parse(login).unwrap(),
            reads: Readable::these([self.shop.clone()].into()).unwrap(),
        };
        let (state, team) = (State((*state).clone()), super::Team(id.clone()));
        let read = super::project_list::list(state, team, axum::Extension(caller)).await.ok().unwrap().0;
        [self.ask(Method::GET, "projects", None).await, to_the_agent, serde_json::to_value(read).unwrap()]
    }
}

/// Each project of `list`: its name, whether it is live and taken down, and why its newest deployment waits.
fn said(list: &Value) -> Vec<(&str, bool, bool, Option<&str>)> {
    let shown = |project: &Value, field: &str| project[field].is_object();
    let projects = list.as_array().unwrap().iter();
    projects
        .map(|p| {
            let (name, waits) = (p["name"].as_str().unwrap(), p["newest"]["waits"].as_str());
            (name, shown(p, "production"), shown(p, "taken_down"), waits)
        })
        .collect()
}

#[tokio::test]
async fn each_of_two_teams_is_told_of_its_own_projects_alone_and_a_reader_of_those_it_may_read() {
    let plane = plane(state());
    let octocat = Deployed::of(&plane, "octocat").await;
    let [alone, ..] = octocat.told().await;
    let hubot = Deployed::of(&plane, "hubot").await;
    let [person, agent, reader] = octocat.told().await;
    assert_eq!(person, alone, "as before the other team had anything");

    let behind_blog = "srv_octocat_home is building octocat-blog, and this build is next in line";
    let behind_wiki = "srv_octocat_next is building octocat-wiki, and this build is next in line";
    let expected = [
        ("octocat-blog", false, false, None),
        ("octocat-docs", false, false, Some(behind_wiki)),
        ("octocat-later", false, false, None),
        ("octocat-shop", true, false, Some(behind_blog)),
        ("octocat-wiki", false, true, None),
    ];
    assert_eq!(said(&person), expected);
    let urls = |list: &Value, at: usize| list[at]["url"].as_str().unwrap().to_owned();
    assert_eq!(urls(&person, 3), "https://www.octocat-shop.example");
    assert!(urls(&person, 2).ends_with(".weft.test"), "its domain is not verified: {person}");

    let another = "srv_octocat_home is building another app, and this build is next in line";
    assert_eq!(said(&reader), [("octocat-shop", true, false, Some(another))]);
    assert!(!reader.to_string().contains("blog"), "{reader}");
    assert_eq!(agent, reader[0], "what both are told of it is the same");

    let [theirs, ..] = hubot.told().await;
    assert!(!theirs.to_string().contains("octocat"), "{theirs}");
    assert_eq!(format!("{:?}", said(&theirs)), format!("{expected:?}").replace("octocat", "hubot"));
}
