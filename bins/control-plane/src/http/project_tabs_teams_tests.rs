//! What the tabs of a project's page say (`domains.list`, `uptime.get`, `metrics.get`, `env.list`, `jobs.list`) of each
//! project of a team with a row of every kind they are made of, beside another team whose projects have the same names.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use axum::Router;
use axum::http::Method;
use serde_json::{Value, json};
use weft_adapter_fakes::{ManualClock, MemoryResolver};
use weft_domain::{
    BuildEnd, CloudKind, EdgeRecord, Found, Fullness, MinuteTotals, Resolved, RevisionId, SaidTls,
    ServerApps, ServerTls,
};
use weft_ports::{AppStateStore, EdgeStore, MINUTE_MS, MetricRow, MetricStore, UptimeProbe};

use super::project_list_teams_tests::{Deployed, plane};
use super::server_list_teams_tests::NOW;
use super::tests::{call, state};
use crate::state::{AppState, Stores};

/// What `octocat`'s team is told where it is alone, a call a line with its status and its answer. `WEFT_WRITE=1` writes it.
const OCTOCATS: &str = include_str!("project_tabs_teams_tests.txt");

/// What the projects of both teams begin with.
const PREFIX: &str = "acme";

const TABS: [&str; 5] = ["domains", "uptime", "metrics", "env", "jobs"];

/// Answers each check with this status.
struct Answers(u16);

impl UptimeProbe for Answers {
    async fn check(&self, _: &str) -> Found {
        Found::Answered { status: self.0, took_ms: 7 }
    }
}

/// A team as `projects.list` is tried with (`Deployed`):
/// - `shop`, live at a domain of its own, has another that `home` was refused a certificate for, a preview, minutes of both with their fullest
///   instances, an outage, a variable and a job. `next`, which runs nothing of it, speaks of its domain too;
/// - `docs`, booked to move, `blog`, moved, and `later`, never deployed, have a domain that points by address;
/// - `mine-<login>` is a name that only this team has a project of.
pub(super) struct Tabbed<'a, S: Stores> {
    state: &'a AppState<S>,
    deployed: Deployed<'a, S>,
    live: RevisionId,
    preview: RevisionId,
}

impl<'a, S: Stores> Tabbed<'a, S> {
    pub(super) async fn of(plane: &'a (AppState<S>, Router, Arc<MemoryResolver>), login: &'a str) -> Self {
        let deployed = Deployed::with_names(plane, login, PREFIX).await;
        let (state, shop) = (&plane.0, deployed.shop.clone());
        let live = state.deployments().list(&shop).await.unwrap().production.unwrap();
        let started = json!({"branch": "feature/login"});
        let path = |rest: &str| format!("{}/{rest}", deployed.path("shop"));
        let preview = deployed.ask(Method::POST, &path("deployments"), Some(started)).await;
        let preview = RevisionId::parse(preview["id"].as_str().unwrap()).unwrap();
        let built = BuildEnd::Ready;
        state.deployments().finish(&shop, &preview, built, Vec::new(), None, None).await.unwrap();

        deployed
            .ask(Method::PUT, &path("env/API_URL"), Some(json!({"value": "x", "no_redeploy": true})))
            .await;
        deployed.ask(Method::POST, &path("jobs"), Some(json!({"path": format!("/{login}")}))).await;
        let refused = format!("secure.{login}-shop.com");
        let home = "203.0.113.1".parse().unwrap();
        plane.2.answer(&refused, Resolved { aliases: Vec::new(), addresses: vec![home] });
        for (project, domain) in [
            ("shop", refused),
            ("docs", format!("{login}-docs.example")),
            ("later", format!("{login}-later.example")),
        ] {
            let domain = json!({"domain": domain});
            deployed.ask(Method::POST, &format!("{}/domains", deployed.path(project)), Some(domain)).await;
        }
        let mine = json!({"name": format!("mine-{login}"), "repo": "acme/mine"});
        deployed.ask(Method::POST, "projects", Some(mine)).await;

        let tabbed = Self { state, deployed, live, preview };
        tabbed.is_measured().await;
        tabbed.goes_down().await;
        tabbed.is_refused_a_certificate().await;
        tabbed
    }

    async fn is_measured(&self) {
        let minute = NOW.as_millis() - NOW.as_millis() % MINUTE_MS;
        let row = |revision: &RevisionId, server: &str, ago: u64, used_mb: u64| MetricRow {
            revision: revision.to_string(),
            server: self.deployed.team.server(server).to_string(),
            minute: minute - ago * MINUTE_MS,
            totals: MinuteTotals {
                requests: 10 + ago,
                ok: 9 + ago,
                fullest: Some(Fullness { used_mb, limit_mb: 512 }),
                ..MinuteTotals::default()
            },
        };
        let (live, preview) = (&self.live, &self.preview);
        let rows = vec![
            row(live, "home", 1, 84),
            row(live, "more", 1, 90),
            row(preview, "more", 0, 61),
            row(live, "home", 70, 500),
        ];
        self.state.metrics.record(&self.deployed.shop, rows, NOW).await.unwrap();
    }

    async fn goes_down(&self) {
        let (team, name) = (&self.deployed.team, self.deployed.team.called("shop"));
        let shop = self.state.projects().get(&team.id, &name).await.unwrap();
        for (ago, status) in [(90, 200), (3, 200), (2, 502), (1, 502)] {
            let mut then = self.state.clone();
            then.clock = Arc::new(ManualClock::at(NOW.as_millis() - ago * MINUTE_MS));
            assert!(then.uptime().check(&shop, &Answers(status), &*then.activity).await.unwrap().is_some());
        }
    }

    async fn is_refused_a_certificate(&self) {
        let team = &self.deployed.team;
        for (server, detail) in [("home", "the authority found no answer"), ("next", "not for you to say")] {
            let said = SaidTls {
                host: format!("secure.{}-shop.com", team.login),
                state: "refused".to_owned(),
                detail: Some(detail.to_owned()),
                ..SaidTls::default()
            };
            let (server, tls) = (team.server(server), ServerTls::held([said]));
            let said = ServerApps { server, at: NOW, apps: Vec::new(), tls };
            self.state.app_states.record(&team.id, said).await.unwrap();
        }
    }

    async fn tell(&self, path: &str) -> String {
        let (app, token) = (self.deployed.app, &self.deployed.team.token);
        let (status, answer) = call(app, Method::GET, &format!("/v1/{path}"), None, Some(token)).await;
        format!("{path} {} {answer}", status.as_u16())
    }

    /// What the team is told, a call a line: every tab of every project, of those it has no project of, and of one
    /// deployment, then the domains with Weft's names in DNS, and last with an edge address.
    pub(super) async fn told(&self) -> String {
        let mut told = Vec::new();
        for project in ["blog", "docs", "later", "shop", "wiki", "nothing", "Not-A-Name"] {
            for tab in TABS {
                told.push(self.tell(&format!("{}/{tab}", self.deployed.path(project))).await);
            }
        }
        for tab in TABS {
            // The other team's.
            let other = if self.deployed.team.login == "octocat" { "hubot" } else { "octocat" };
            told.push(self.tell(&format!("projects/mine-{other}/{tab}")).await);
        }
        for (project, asked) in [
            ("shop", format!("deployment={}", self.live)),
            ("shop", format!("deployment={}&minutes=1", self.preview)),
            ("shop", "minutes=1440".to_owned()),
            ("shop", "deployment=rev_unknown".to_owned()),
            ("shop", "deployment=not%20an%20id".to_owned()),
            ("blog", format!("deployment={}", self.live)),
            ("nothing", "deployment=not%20an%20id".to_owned()),
        ] {
            told.push(self.tell(&format!("{}/metrics?{asked}", self.deployed.path(project))).await);
        }
        self.state.names_published.store(true, Ordering::Relaxed);
        self.tell_domains(&mut told).await;
        self.state.names_published.store(false, Ordering::Relaxed);
        self.starts_an_edge().await;
        self.tell_domains(&mut told).await;
        let edge = self.state.servers.edge(&self.deployed.team.id).await.unwrap().unwrap();
        assert!(self.state.servers.forget_edge(&edge.team, edge.revision).await.unwrap());
        told.join("\n") + "\n"
    }

    async fn tell_domains(&self, told: &mut Vec<String>) {
        for project in ["blog", "docs", "later", "shop", "wiki"] {
            told.push(self.tell(&format!("{}/domains", self.deployed.path(project))).await);
        }
    }

    async fn starts_an_edge(&self) {
        let edge = EdgeRecord {
            team: self.deployed.team.id.clone(),
            cloud: CloudKind::Hetzner,
            address_id: format!("edge-{}", self.deployed.team.login),
            address: "198.51.100.9".parse().unwrap(),
            region: None,
            holder: Some(self.deployed.team.server("home")),
            standby: None,
            routes: Default::default(),
            revision: 1,
            since: NOW,
            ending: None,
            names_left: None,
            read_at: None,
        };
        self.state.servers.start_edge(&edge).await.unwrap();
    }
}

/// The JSON of the first line of `told` for `path`.
fn line(told: &str, path: &str) -> Value {
    let of_it = |line: &str| Some(line.strip_prefix(path)?.strip_prefix(" 200 ")?.to_owned());
    let found = told.lines().find_map(of_it).unwrap_or_else(|| panic!("no {path}: {told}"));
    serde_json::from_str(&found).unwrap()
}

#[tokio::test]
async fn each_tab_of_a_project_says_the_same_beside_a_team_whose_projects_have_the_same_names() {
    let plane = plane(state());
    let octocat = Tabbed::of(&plane, "octocat").await;
    let alone = octocat.told().await;
    if std::env::var_os("WEFT_WRITE").is_some() {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/src/http/project_tabs_teams_tests.txt");
        std::fs::write(file, &alone).unwrap();
        return;
    }
    assert_eq!(alone, OCTOCATS);
    let hubot = Tabbed::of(&plane, "hubot").await;
    assert_eq!(octocat.told().await, alone, "beside another team");
    let theirs = hubot.told().await;
    assert!(!theirs.replace("mine-octocat", "").contains("octocat"), "{theirs}");
    assert_eq!(theirs.lines().count(), alone.lines().count());

    // What the lines say, for who reads this and not them.
    let refused = |project: &str| {
        let of_it = format!("projects/{project}/");
        alone.lines().filter(|line| line.starts_with(&of_it) && line.contains(" 404 ")).count()
    };
    assert_eq!(refused("mine-hubot"), TABS.len(), "another team's project is not found");
    let domains = line(&alone, "projects/acme-shop/domains");
    assert_eq!(domains["domains"][0]["status_detail"], "the authority found no answer", "{domains}");
    let uptime = line(&alone, "projects/acme-shop/uptime");
    let said = [&uptime["url"], &uptime["status"], &uptime["checked"], &uptime["answered"]];
    assert_eq!(said, [&json!("https://www.octocat-shop.example/"), &json!("down"), &json!(4), &json!(2)]);
    assert_eq!(uptime["checks"].as_array().unwrap().len(), 3, "the last hour's: {uptime}");
    let metrics = line(&alone, "projects/acme-shop/metrics");
    let fullest = [&metrics["fullest_production"]["used_mb"], &metrics["fullest_previews"]["used_mb"]];
    assert_eq!(fullest, [90, 61], "{metrics}");
    let docs = line(&alone, "projects/acme-docs/domains");
    assert_eq!(docs["target"]["addresses"], json!(["203.0.113.3"]), "of the server it moves to: {docs}");
}
