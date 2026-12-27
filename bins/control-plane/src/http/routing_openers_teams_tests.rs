//! Who may open the apps of a team that has one of every way in, beside another team that has the same. The same world is
//! made on Postgres in `database_trips_routes_tests`, where one statement reads what the stores in memory are asked for one
//! by one (decision 0265).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use weft_adapter_fakes::FakeGitHub;
use weft_adapter_postgres::RoutingOpeners;
use weft_application::ServerKeys;
use weft_domain::network::{Network, NetworkChange, NetworkName};
use weft_domain::{
    BypassToken, GitHubLogin, MAX_BYPASS_TOKENS, MAX_SHARE_LINKS, ProjectId, REVOKED_NAMED_FOR,
    ShareLinkRecord, Standing, Timestamp, TokenScope,
};
use weft_ports::{BypassStore, NetworkStore, ServerStore, ShareLinkStore};

use super::routing_places_teams_tests::{Placed, plane};
use super::server_list_teams_tests::NOW;
use super::session_tests::{send, signed_in};
use super::tests::state;
use crate::state::{AppState, Stores};

/// `state`, where people sign in with GitHub, and its router.
pub(super) fn signing_in<S: Stores>(state: AppState<S>) -> (AppState<S>, Router) {
    plane(state.with_github(Arc::new(FakeGitHub::default())))
}

/// A team as `Placed::of` makes it, with every way in:
/// - `shop` revoked two links that tables name and two that ran out too long ago for it, and has one that is good;
/// - `shop` has a bypass token of each scope;
/// - `wiki`, which is taken down, has a revoked link and a token of its own;
/// - a member GitHub has told of, and one who never signed in;
/// - two networks, `wiki` in one of them.
pub(super) struct Opened<'a, S: Stores>(Placed<'a, S>);

impl<'a, S: Stores> Opened<'a, S> {
    pub(super) async fn of(plane: &'a (AppState<S>, Router), login: &'a str) -> Self {
        let opened = Self(Placed::of(plane, login).await);
        let Placed { team, .. } = &opened.0;
        let [shop, inner, docs, wiki] = [
            opened.id("shop").await,
            opened.id("inner").await,
            opened.id("docs").await,
            opened.id("wiki").await,
        ];
        opened.0.ask(Method::POST, "shop/access/allow", json!({"who": "share-links"})).await;
        let (hour, moment) = (Duration::from_secs(3600), Duration::from_millis(1));
        let day_ago = NOW.minus(REVOKED_NAMED_FOR);
        for (link, ends, revoked) in [
            ("revoked", NOW.plus(hour), true),
            ("good", NOW.plus(hour), false),
            ("out", day_ago.plus(moment), true),
            ("forgotten", day_ago, true),
            ("older", day_ago.minus(moment), true),
        ] {
            opened.links(&shop, link, ends, revoked).await;
        }
        opened.links(&wiki, "wikis", NOW.plus(hour), true).await;
        opened.passes(&shop, ("one", NOW), TokenScope::Previews).await;
        opened.passes(&shop, ("all", NOW.plus(moment)), TokenScope::PreviewsAndProduction).await;
        opened.passes(&wiki, ("wikis", NOW), TokenScope::Previews).await;
        let friend = format!("{login}-friend");
        signed_in(team.state, &friend).await;
        assert!(team.state.accounts().add_member(&team.id, &friend).await.unwrap().1);
        opened.joins("backend", [shop, inner, wiki]).await;
        opened.joins("front", [docs]).await;
        opened
    }

    async fn id(&self, project: &str) -> ProjectId {
        self.0.id(project).await
    }

    async fn links(&self, project: &ProjectId, link: &str, ends: Timestamp, revoked: bool) {
        let (links, login) = (&self.0.team.state.share_links, self.0.team.login);
        let id = format!("shl_{login}_{link}");
        let made = ShareLinkRecord {
            id: id.clone(),
            branch: "feature".to_owned(),
            made_by: login.to_owned(),
            made_at: Timestamp::from_millis(1),
            expires_at: ends,
            revoked: None,
        };
        links.add(project, made, (MAX_SHARE_LINKS, Timestamp::from_millis(0))).await.unwrap();
        if revoked {
            assert!(links.revoke(project, &id, login, NOW).await.unwrap().is_some());
        }
    }

    async fn passes(&self, project: &ProjectId, (token, created_at): (&str, Timestamp), scope: TokenScope) {
        let (tokens, login) = (&self.0.team.state.bypass_tokens, self.0.team.login);
        let (id, digest) = (format!("byp_{login}_{token}"), format!("digest-{login}-{token}"));
        let kept = BypassToken { id, digest, scope, created_at };
        tokens.add(project, kept, MAX_BYPASS_TOKENS).await.unwrap();
    }

    async fn joins<const N: usize>(&self, network: &str, projects: [ProjectId; N]) {
        let (networks, team) = (&self.0.team.state.networks, &self.0.team.id);
        let name = NetworkName::parse(&format!("{}-{network}", self.0.team.login)).unwrap();
        networks.create(Network::new(team.clone(), name.clone())).await.unwrap();
        let joined = networks.change(team, &name, NetworkChange::Add(BTreeSet::from(projects))).await;
        assert_eq!(joined.unwrap().unwrap().projects.len(), N);
    }

    /// Who may open its apps, as its stores say it.
    pub(super) async fn read(&self) -> RoutingOpeners {
        S::routing_openers(self.0.team.state, &self.0.team.id).await.unwrap()
    }

    /// What `GET /v1/agent/routes` answers each of the team's servers, by its name.
    pub(super) async fn tables(&self) -> BTreeMap<String, String> {
        let (state, team) = (self.0.team.state, &self.0.team.id);
        let mut tables = BTreeMap::new();
        let servers = state.servers.list(team).await.unwrap();
        for server in servers.into_iter().filter(|server| server.standing != Standing::Retired) {
            let key = ServerKeys { auth: state.server_keys.as_ref() }.issue(team, &server.id);
            let headers = [(header::AUTHORIZATION, &*format!("Bearer {key}"))];
            let path = format!("/v1/agent/routes?server={}", server.id);
            let sent = send(self.0.app, Method::GET, &path, &headers, None).await;
            assert_eq!(sent.status, StatusCode::OK, "{path}");
            let name = server.id.as_str().split('_').next_back().unwrap().to_owned();
            tables.insert(name, String::from_utf8(sent.body).unwrap());
        }
        tables
    }
}

#[tokio::test]
async fn each_of_two_teams_is_opened_by_its_own_alone() {
    let plane = signing_in(state());
    let octocat = Opened::of(&plane, "octocat").await;
    let alone = octocat.tables().await;
    let hubot = Opened::of(&plane, "hubot").await;
    let ours = octocat.tables().await;
    assert_eq!(ours, alone, "as before the other team had anything");
    let read = format!("{:?}", octocat.read().await);
    assert!(read.contains("octocat") && !read.contains("hubot"), "{read}");
    for table in hubot.tables().await.values() {
        assert!(!table.contains("octocat"), "{table}");
    }

    let [shop, wiki] = [octocat.id("shop").await, octocat.id("wiki").await];
    let home: Value = serde_json::from_str(&ours["home"]).unwrap();
    let access = home["access"].as_array().unwrap().iter().find(|of| of["project"] == shop.as_str()).unwrap();
    assert_eq!(access["revoked_links"], json!(["shl_octocat_out", "shl_octocat_revoked"]));
    let token = |token: &str, scope: &str| json!({"project": shop.as_str(), "digest": format!("digest-octocat-{token}"), "scope": scope});
    assert_eq!(home["bypass"], json!([token("one", "previews"), token("all", "previews-and-production")]));
    let friend = weft_testkit::github_account(&GitHubLogin::parse("octocat-friend").unwrap()).id();
    assert_eq!(home["sign_in"]["members"], json!(["octocat", "octocat-friend"]));
    assert_eq!(home["sign_in"]["member_ids"], json!({"octocat-friend": friend}));
    for (server, table) in &ours {
        assert!(!table.contains("hubot") && !table.contains("wikis"), "{server}: {table}");
        assert!(
            table.contains("shl_octocat_out") && table.contains("digest-octocat-one"),
            "{server}: {table}"
        );
    }
    let networks = octocat.read().await.networks;
    let named: Vec<_> = networks.iter().map(|n| (n.name.as_str(), n.projects.contains(&wiki))).collect();
    assert_eq!(named, [("octocat-backend", true), ("octocat-front", false)], "one taken down too");
}
