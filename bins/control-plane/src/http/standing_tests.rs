//! Where the projects of a team stand, each told from what was read once for all of them: the address production is shown
//! at, a takedown, and why a build waits. Whatever the list says of a project, the project alone says too, and nothing of
//! another team changes it.

use std::sync::Arc;

use axum::Router;
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use weft_adapter_fakes::{MemoryCertificates, MemoryResolver};
use weft_domain::{
    AgentReport, BuildEnd, EdgeRecord, EnvTarget, Move, MoveCause, MoveId, MovePhase, Placement, ProjectId,
    Resolved, RevisionId, ServerId, TeamId,
};
use weft_ports::{Clock as _, EdgeStore as _, MoveStore as _, ServerStore as _};

use super::router;
use super::session_tests::{cookie, send, signed_in};
use super::tests::{State, agent, authed, state};

const EDGE: &str = "95.217.0.50";
const NO_ROOM: &str = "no server labelled `preview` has 256 MB free (the most free is 24 MB)";

struct Plane {
    state: State,
    app: Router,
    resolver: Arc<MemoryResolver>,
}

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

impl Plane {
    fn new() -> Self {
        let resolver = Arc::new(MemoryResolver::default());
        let certificates = MemoryCertificates::default();
        let checks = crate::domain_checks::DomainChecking::new(Arc::clone(&resolver), certificates, false);
        let state = state().with_domain_checks(checks);
        Self { app: router(state.clone()), state, resolver }
    }

    async fn ask(&self, method: Method, path: &str, body: Option<Value>) -> Value {
        let (status, said) = authed(&self.app, method, &format!("/v1/{path}"), body).await;
        assert!(status.is_success(), "{path}: {said}");
        said
    }

    async fn calls_in(&self, team: &TeamId, id: &str, address: &str, memory_mb: u64) {
        let address = Some(address.parse().unwrap());
        let report =
            AgentReport { address, takes_memory: true, ..AgentReport::new("0.3.0", Some(memory_mb)) };
        let now = self.state.clock.now();
        assert!(self.state.servers.seen(&server(id), team, &report, now).await.unwrap());
    }

    async fn place(&self, project: &ProjectId, on: &str, memory_mb: u64) {
        let (environment, placed_at) = (EnvTarget::Production, self.state.clock.now());
        let placement =
            Placement { project: project.clone(), environment, server: server(on), memory_mb, placed_at };
        assert_eq!(self.state.servers.place(placement.clone()).await.unwrap(), Some(placement));
    }

    async fn id(&self, name: &str) -> ProjectId {
        self.state.projects().get(&TeamId::first(), name).await.unwrap().id
    }

    async fn made(&self, name: &str) -> ProjectId {
        let project = json!({"name": name, "repo": format!("acme/{name}")});
        self.ask(Method::POST, "projects", Some(project)).await;
        self.id(name).await
    }

    /// `name` with a live production, and a domain of its own that DNS leads to `address`.
    async fn live(&self, name: &str, address: &str) -> ProjectId {
        let project = self.made(name).await;
        let started = self.ask(Method::POST, &format!("projects/{name}/deployments"), None).await;
        let revision = RevisionId::parse(started["id"].as_str().unwrap()).unwrap();
        let (deployments, ready) = (self.state.deployments(), BuildEnd::Ready);
        deployments.finish(&project, &revision, ready, Vec::new(), None, None).await.unwrap();
        let resolved = Resolved { aliases: Vec::new(), addresses: vec![address.parse().unwrap()] };
        self.resolver.answer(&format!("{name}.example"), resolved);
        project
    }

    async fn domain(&self, name: &str) {
        let domain = json!({"domain": format!("{name}.example")});
        self.ask(Method::POST, &format!("projects/{name}/domains"), Some(domain)).await;
    }

    async fn book(&self, project: &ProjectId, from: &str, to: &str, memory_mb: u64) {
        let now = self.state.clock.now();
        let booking = Move {
            id: MoveId::parse(&format!("mov_{project}")).unwrap(),
            team: TeamId::first(),
            project: project.clone(),
            environment: EnvTarget::Production,
            from: server(from),
            to: server(to),
            memory_mb,
            phase: MovePhase::Booked,
            cause: MoveCause::Drain,
            booked_at: now,
            changed_at: now,
            names_at: None,
            led_at: None,
            why: None,
        };
        assert!(self.state.servers.book(booking).await.unwrap());
    }

    /// A project of each kind, on four servers that are nearly full.
    async fn with_one_of_each() -> Self {
        let plane = Self::new();
        for (n, memory_mb) in [(1, 1280), (2, 774), (3, 250), (4, 250)] {
            plane.calls_in(&TeamId::first(), &format!("srv_{n}"), &format!("95.217.0.{n}"), memory_mb).await;
        }
        for (name, leads_to, on, memory_mb) in [
            ("verified", "95.217.0.1", Some("srv_1"), 512),
            ("elsewhere", "203.0.113.9", Some("srv_1"), 512),
            ("left", "95.217.0.3", Some("srv_3"), 250),
            ("moving", "95.217.0.2", Some("srv_1"), 250),
            ("down", "95.217.0.2", Some("srv_2"), 500),
            ("nowhere", "95.217.0.2", None, 0),
            ("edged", EDGE, None, 0),
            ("private", "95.217.0.1", None, 0),
        ] {
            let project = plane.live(name, leads_to).await;
            if let Some(on) = on {
                plane.place(&project, on, memory_mb).await;
            }
        }
        for (name, from, to) in [("moving", "srv_1", "srv_2"), ("left", "srv_3", "srv_4")] {
            plane.book(&plane.id(name).await, from, to, 250).await;
        }
        let reason = Some(json!({"reason": "Phishing"}));
        plane.ask(Method::POST, "abuse/takedowns/down", reason).await;
        let private = Some(json!({"private": "on"}));
        plane.ask(Method::PUT, "projects/private/access/private", private).await;
        plane.made("waiting").await;
        plane.ask(Method::POST, "projects/waiting/deployments", Some(json!({"branch": "new"}))).await;
        plane
    }

    /// Each project's domain, checked for the first time: a check is kept for a while.
    async fn add_domains(&self) {
        for name in ["verified", "elsewhere", "left", "moving", "down", "nowhere", "edged"] {
            self.domain(name).await;
        }
    }

    /// The list, once each project alone has said the same, and its deployments the same address and reason.
    async fn list(&self) -> Vec<Value> {
        let list = self.ask(Method::GET, "projects", None).await.as_array().unwrap().clone();
        for project in &list {
            let name = project["name"].as_str().unwrap();
            assert_eq!(&self.ask(Method::GET, &format!("projects/{name}"), None).await, project);
            let deployments = self.ask(Method::GET, &format!("projects/{name}/deployments"), None).await;
            for deployment in deployments.as_array().unwrap() {
                let standing =
                    &project[if deployment["production"] == true { "production" } else { "newest" }];
                let of = |view: &Value| (view["id"].clone(), view["url"].clone(), view["waits"].clone());
                assert_eq!(of(deployment), of(standing), "{name}");
            }
        }
        list
    }
}

/// The projects of `list` shown at their own domain, by name.
fn at_their_own(list: &[Value]) -> Vec<&str> {
    let own = |p: &&Value| p["url"] == format!("https://{}.example", p["name"].as_str().unwrap());
    let mut names: Vec<&str> = list.iter().filter(own).map(|p| p["name"].as_str().unwrap()).collect();
    names.sort_unstable();
    names
}

fn of<'a>(list: &'a [Value], name: &str) -> &'a Value {
    list.iter().find(|project| project["name"] == name).unwrap()
}

#[tokio::test]
async fn each_project_is_told_from_its_own_among_many() {
    let plane = Plane::with_one_of_each().await;
    plane.add_domains().await;
    let list = plane.list().await;
    assert_eq!(at_their_own(&list), ["down", "moving", "nowhere", "verified"], "{list:?}");
    assert_eq!(of(&list, "private")["url"], "http://private.internal");
    for project in &list {
        assert_eq!(project.get("taken_down").is_some(), project["name"] == "down", "{project}");
        let waits = &project["newest"]["waits"];
        assert_eq!(waits, &if project["name"] == "waiting" { json!(NO_ROOM) } else { Value::Null });
    }
}

#[tokio::test]
async fn in_edge_mode_a_domain_is_verified_at_the_edge_address_and_at_no_server() {
    let plane = Plane::with_one_of_each().await;
    let edge = EdgeRecord {
        team: TeamId::first(),
        cloud: weft_domain::CloudKind::Hetzner,
        address_id: "ip-1".into(),
        address: EDGE.parse().unwrap(),
        region: None,
        holder: Some(server("srv_1")),
        standby: None,
        routes: Default::default(),
        revision: 0,
        since: plane.state.clock.now(),
        ending: None,
        names_left: None,
        read_at: None,
    };
    plane.state.servers.start_edge(&edge).await.unwrap();
    plane.add_domains().await;
    assert_eq!(at_their_own(&plane.list().await), ["edged"]);
}

/// The other team's server is full and its project taken down, and each says nothing of the other's.
#[tokio::test]
async fn nothing_of_another_team_changes_what_a_teams_projects_say() {
    let plane = Plane::with_one_of_each().await;
    plane.add_domains().await;
    let before = plane.list().await;

    let theirs = TeamId::parse("team_hubot").unwrap();
    plane.state.accounts().add_member(&theirs, "hubot").await.unwrap();
    let jar = cookie(&signed_in(&plane.state, "hubot").await);
    let ask = async |method: Method, path: &str, body: Option<Value>| -> Value {
        let headers = [(header::COOKIE, jar.as_str()), (header::ORIGIN, "http://cp.weft.test")];
        let sent = send(&plane.app, method, &format!("/v1/{path}"), &headers, body).await;
        assert!(sent.status.is_success(), "{path}: {}", String::from_utf8_lossy(&sent.body));
        serde_json::from_slice(&sent.body).unwrap()
    };
    plane.calls_in(&theirs, "srv_theirs", "198.51.100.7", 512).await;
    ask(Method::POST, "projects", Some(json!({"name": "theirs", "repo": "hubot/theirs"}))).await;
    let roomy = Some(json!({"branch": "new"}));
    ask(Method::POST, "projects/theirs/deployments", roomy).await;
    let list = ask(Method::GET, "projects", None).await;
    assert_eq!(list[0]["newest"].get("waits"), None, "its own server has room, however full another's is");

    let project = plane.state.projects().get(&theirs, "theirs").await.unwrap();
    plane.place(&project.id, "srv_theirs", 512).await;
    let down = weft_domain::abuse::Takedown {
        project: project.id,
        by: weft_domain::abuse::TakenDownBy::Operator,
        reason: "Phishing".to_owned(),
        at: plane.state.clock.now(),
    };
    weft_ports::AbuseStore::take_down(&*plane.state.reports, &down).await.unwrap();
    let list = ask(Method::GET, "projects", None).await;
    let full = "no server labelled `preview` has 256 MB free (the most free is 0 MB)";
    assert_eq!((list.as_array().unwrap().len(), &list[0]["newest"]["waits"]), (1, &json!(full)));
    assert!(list[0]["taken_down"].is_object(), "{list}");
    assert_eq!(plane.list().await, before);
}

/// A client let in to read one project reads why its build waits, though what fills the servers is not its to see.
#[tokio::test]
async fn a_reader_of_one_project_is_told_why_it_waits_by_the_room_every_project_takes() {
    let plane = Plane::with_one_of_each().await;
    let reads = weft_domain::Readable::these(vec![plane.id("waiting").await].into_iter().collect()).unwrap();
    let of = weft_domain::GitHubLogin::parse("octocat").unwrap();
    let caller =
        weft_domain::Caller::Reader { id: "tok_1".to_owned(), client: "Claude".to_owned(), of, reads };
    let team = super::Team(TeamId::first());
    let state = axum::extract::State(plane.state.clone());
    let listed = super::project_list::list(state, team, axum::Extension(caller)).await.ok().unwrap().0;
    let said: Vec<_> = listed.iter().map(|p| p.newest.as_ref().and_then(|n| n.waits.as_deref())).collect();
    assert_eq!(said, [Some(NO_ROOM)]);
}

/// What a dry run of `name`'s `branch` says: its server, or why it waits.
async fn dry_run(plane: &Plane, name: &str, branch: &str) -> (Value, Value) {
    let dry = Some(json!({"branch": branch, "dry_run": true}));
    let plan = plane.ask(Method::POST, &format!("projects/{name}/deployments"), dry).await;
    (plan["server"].clone(), plan["waits"].clone())
}

#[tokio::test]
async fn a_dry_run_gives_the_reason_to_wait_that_the_list_gives() {
    let plane = Plane::with_one_of_each().await;
    assert_eq!(dry_run(&plane, "waiting", "new").await, (Value::Null, json!(NO_ROOM)));
}

/// An app that nothing serves yet and that is booked to move builds where it moves to: a dry run says that server, whose
/// other build the list says it waits behind.
#[tokio::test]
async fn a_dry_run_names_the_server_whose_work_the_list_says_the_deploy_waits_behind() {
    let plane = Plane::new();
    plane.calls_in(&TeamId::first(), "srv_1", "95.217.0.1", 4096).await;
    let (shop, _) = (plane.made("shop").await, plane.made("blog").await);
    plane.place(&shop, "srv_1", 512).await;
    plane.calls_in(&TeamId::first(), "srv_2", "95.217.0.2", 8192).await;
    plane.ask(Method::POST, "projects/blog/deployments", None).await;
    let hello = json!({"server": "srv_2", "memory_mb": 8192, "address": "95.217.0.2"});
    let (status, claimed) = agent(&plane.app, "/v1/agent/claim", hello).await;
    assert_eq!((status, &claimed["job"]["work"]["repo"]), (StatusCode::OK, &json!("acme/blog")), "{claimed}");
    plane.book(&shop, "srv_1", "srv_2", 512).await;
    plane.ask(Method::POST, "projects/shop/deployments", None).await;

    let list = plane.list().await;
    let waits = &of(&list, "shop")["newest"]["waits"];
    assert_eq!(waits, "srv_2 is building blog, and this build is next in line");
    assert_eq!(dry_run(&plane, "shop", "main").await, (json!("srv_2"), Value::Null));
}
