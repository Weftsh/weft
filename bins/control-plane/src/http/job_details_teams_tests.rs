//! What a server is handed with each kind of job, field by field, in a team with a project of every kind a job may be told
//! of, beside another team whose projects have the same names.

use std::sync::Arc;

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_fakes::{FakeBuckets, ManualClock, MemoryStore};
use weft_application::ServerKeys;
use weft_domain::{
    BucketPlace, CustomDomain, EnvName, ProjectId, ServerId, Spread, SpreadEvent, SpreadPhase, TeamId,
    failover,
};
use weft_ports::{Clock as _, DomainStore as _, EnvStore as _, ObjectStore as _, SpreadStore as _};

use super::router;
use super::server_list_teams_tests::NOW;
use super::tests::{TOKEN, agent, call, state};
use crate::state::{AppState, Stores};

/// What `octocat`'s servers are handed where its team is alone, a job a line. `WEFT_WRITE=1` writes it.
const OCTOCATS: &str = include_str!("job_details_teams_tests.txt");

const ARCHIVE: &[u8] = b"a folder, packed";

/// A control plane at `NOW`, whose teams' bucket is the one returned.
pub(super) fn plane<S: Stores>(mut state: AppState<S>) -> (AppState<S>, Arc<FakeBuckets>, Arc<MemoryStore>) {
    let buckets = Arc::new(FakeBuckets::default());
    let bucket = buckets.make("builds", "key", "secret");
    state.clock = Arc::new(ManualClock::at(NOW.as_millis()));
    (state.with_buckets(Arc::clone(&buckets)), buckets, bucket)
}

/// A team with the servers `home` and `more`, and what each was handed.
struct Handed<'a, S: Stores> {
    state: &'a AppState<S>,
    app: Router,
    login: &'a str,
    id: TeamId,
    token: String,
    told: String,
}

impl<S: Stores> Handed<'_, S> {
    async fn asks(&self, method: Method, path: &str, body: Value) -> Value {
        let path = format!("/v1/projects{path}");
        let (status, said) = call(&self.app, method, &path, Some(body), Some(&self.token)).await;
        assert!(status.is_success(), "{path}: {said}");
        said
    }

    /// A project, at a domain of its own unless it is to be private.
    async fn project(&self, name: &str) -> ProjectId {
        let repo = format!("{}/{name}", self.login);
        let made = self.asks(Method::POST, "", json!({"name": name, "repo": repo})).await;
        let id = ProjectId::parse(made["id"].as_str().unwrap()).unwrap();
        if name != "vault" {
            let domain = CustomDomain::parse(&format!("{name}.{}.example", self.login), &[]).unwrap();
            self.state.custom_domains.add(&id, &domain).await.unwrap();
        }
        id
    }

    async fn deploys(&self, project: &str, body: Value) -> String {
        let made = self.asks(Method::POST, &format!("/{project}/deployments"), body).await;
        made["id"].as_str().unwrap().to_owned()
    }

    fn server(&self, name: &str) -> ServerId {
        ServerId::parse(&format!("srv_{}_{name}", self.login)).unwrap()
    }

    async fn says(&self, server: &str, path: &str, mut body: Value) -> Value {
        let server = self.server(server);
        body["server"] = json!(server.as_str());
        let key = ServerKeys { auth: self.state.server_keys.as_ref() }.issue(&self.id, &server);
        let path = format!("/v1/agent/{path}");
        let (status, said) = call(&self.app, Method::POST, &path, Some(body), Some(&key)).await;
        assert_eq!(status, StatusCode::OK, "{path}: {said}");
        said
    }

    /// The job `server` is handed as it says `more` of itself.
    async fn claims(&self, server: &str, more: Value) -> Value {
        let mut hello = json!({"memory_mb": 65_536, "arch": "x86_64", "builds_ahead": true, "spreads": true,
                               "takes_memory": true, "folder": format!("fld_{server}")});
        hello.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        self.says(server, "claim", hello).await["job"].clone()
    }

    /// The same, written down as `what` with its work.
    async fn given(&mut self, what: &str, server: &str, more: Value) -> Value {
        let job = self.claims(server, more).await;
        assert!(job.is_object(), "{what}: nothing is handed out");
        // Signed with a key each run makes for itself.
        let mut said = job.clone();
        let key = &mut said["work"]["env"]["WEFT_TOKEN"];
        *key = json!(key.as_str().unwrap().rsplit_once('.').unwrap().0);
        self.told.push_str(&format!("{what}: {said}\n"));
        job
    }

    async fn ends(&self, server: &str, job: &Value, commit: &str) {
        let running =
            json!({"site": {"kind": "server", "command": "npm start"}, "toolchain": {"node": "22.1.0"}});
        let well = json!({"succeeded": true, "commit": commit.repeat(40), "running": running});
        self.says(server, &format!("jobs/{}/report", job["id"].as_str().unwrap()), well).await;
    }

    /// A deploy of `branch` of `project`, written down as `home` builds it.
    async fn built(&mut self, what: &str, project: &str, branch: &str, commit: &str) -> String {
        let revision = self.deploys(project, json!({"branch": branch})).await;
        let job = self.given(what, "home", json!({})).await;
        assert_eq!(job["work"]["revision"], revision, "{what}");
        self.ends("home", &job, commit).await;
        revision
    }

    /// A deploy of `shop` from a folder, which its team's bucket holds if it has one.
    async fn built_of_a_folder(&mut self, what: &str, buckets: &FakeBuckets, bucket: &MemoryStore) {
        let (state, digest) = (self.state, weft_adapter_crypto::sha256_hex(ARCHIVE));
        let shop = state.projects().get(&self.id, "shop").await.unwrap();
        let open = state.storage(&self.id).open(buckets).await.unwrap();
        let bytes = ARCHIVE.len().try_into().unwrap();
        let (upload, _) = state.uploads().create(&shop, bytes, &digest, open.as_ref()).await.unwrap();
        if open.is_some() {
            bucket.put(&upload.key(), ARCHIVE.to_vec()).await.unwrap();
        } else {
            state.uploads().receive(&self.id, &upload.id, ARCHIVE.to_vec(), &digest).await.unwrap();
        }
        self.deploys("shop", json!({"upload": upload.id.as_str()})).await;
        let job = self.given(what, "home", json!({})).await;
        self.ends("home", &job, "f").await;
    }

    async fn spreads(&self, project: &ProjectId, server: &str) {
        let (server, made_at) = (self.server(server), self.state.clock.now());
        let (team, project) = (self.id.clone(), project.clone());
        let phase = SpreadPhase::Starting;
        let spread = Spread { team, project, server, memory_mb: 512, phase, made_at, left_at: None };
        let (project, server) = (spread.project.clone(), spread.server.clone());
        assert!(self.state.servers.spread(spread, failover::cutoff(made_at)).await.unwrap());
        assert!(self.state.servers.advance_spread(&project, &server, SpreadEvent::Serve).await.unwrap());
    }

    /// Deploys of three projects, for production and as previews, and a preview promoted: the id of `shop`, and its first
    /// deployment.
    async fn deploys_each(&mut self) -> (ProjectId, String) {
        // `docs` and `shop` are open, and name each other; `vault` is private, and no other is told of it.
        self.project("docs").await;
        self.project("vault").await;
        self.asks(Method::PUT, "/vault/access/private", json!({"private": "on"})).await;
        self.built("the first of a team", "docs", "main", "1").await;
        self.built("a preview beside it", "docs", "idea", "2").await;
        let shop = self.project("shop").await;
        let greeting = format!("hello {}", self.login);
        self.asks(Method::PUT, "/shop/env/GREETING", json!({"value": greeting})).await;
        let live = self.built("production, placed by this claim", "shop", "main", "3").await;
        self.built("a preview, of a branch that docs has too", "shop", "idea", "4").await;
        let preview = self.built("the same branch again", "shop", "idea", "5").await;
        self.built("a private project", "vault", "main", "6").await;
        self.asks(Method::POST, &format!("/shop/deployments/{preview}/promote"), json!({})).await;
        let promoted = self.given("a promoted preview", "home", json!({})).await;
        self.ends("home", &promoted, "5").await;
        (shop, live)
    }

    async fn runs_on_both(&mut self, shop: &ProjectId, live: &str) {
        // From here on `shop` runs on both.
        assert_eq!(self.claims("more", json!({})).await, Value::Null);
        self.spreads(shop, "more").await;
        let serves = self.built("production, spread over two servers", "shop", "main", "7").await;
        let gone = json!({"missing": [{"project": shop.as_str(), "revision": serves}]});
        let again = self.given("built again where it spreads", "more", gone).await;
        self.ends("more", &again, "7").await;
        self.asks(Method::POST, &format!("/shop/deployments/{live}/promote"), json!({})).await;
        let gone = json!({"missing": [{"project": shop.as_str(), "revision": live}]});
        let again = self.given("built again at home, once an older one serves", "home", gone).await;
        self.ends("home", &again, "3").await;

        for project in ["docs", "shop"] {
            self.deploys(project, json!({"branch": "main"})).await;
        }
        self.given("what keeps home at work", "home", json!({})).await;
        self.given("built ahead for it", "more", json!({})).await;
    }
}

/// What the servers of `login`'s team are handed, a job a line, from its first deploy on.
pub(super) async fn handed<S: Stores>(
    (state, buckets, bucket): &(AppState<S>, Arc<FakeBuckets>, Arc<MemoryStore>),
    login: &str,
) -> String {
    let id = TeamId::parse(&format!("team_{login}")).unwrap();
    let (member, _) = state.accounts().add_member(&id, login).await.unwrap();
    let account = weft_testkit::github_account(&member);
    let token = state.accounts().issue_token(&id, &account).await.unwrap().token;
    let app = router(state.clone());
    let mut team = Handed { state, app, login, id, token, told: String::new() };
    // Too small for any app until `shop` spreads to it, so that `home` has them all.
    for (server, memory_mb) in [("more", 1), ("home", 65_536)] {
        assert_eq!(team.claims(server, json!({"memory_mb": memory_mb})).await, Value::Null);
    }
    let (shop, live) = team.deploys_each().await;
    team.built_of_a_folder("from a folder, with no bucket", buckets, bucket).await;
    let place = BucketPlace::parse("https://s3.example.com", "eu", "builds", None).unwrap();
    state.storage(&team.id).connect(&**buckets, place, "key", "secret").await.unwrap();
    team.built_of_a_folder("from a folder, in the team's bucket", buckets, bucket).await;
    team.runs_on_both(&shop, &live).await;
    team.told
}

#[tokio::test]
async fn each_job_says_the_same_beside_a_team_whose_projects_have_the_same_names() {
    let plane = plane(state());
    let alone = handed(&plane, "octocat").await;
    if std::env::var_os("WEFT_WRITE").is_some() {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/src/http/job_details_teams_tests.txt");
        std::fs::write(file, &alone).unwrap();
        return;
    }
    assert_eq!(alone, OCTOCATS);
    let theirs = handed(&plane, "hubot").await;
    assert_eq!(theirs.lines().count(), alone.lines().count());
    assert!(!theirs.contains("octocat"), "{theirs}");
}

/// Sealed for another name, as a store that was tampered with would hold it. What the job is told of is read after it.
#[tokio::test]
async fn a_build_whose_variables_do_not_open_fails_and_says_which() {
    let (state, ..) = plane(state());
    let app = router(state.clone());
    let own = async |method, path: &str, body| {
        let (status, said) = call(&app, method, &format!("/v1/projects{path}"), body, Some(TOKEN)).await;
        assert!(status.is_success(), "{path}: {said}");
        said
    };
    let made = own(Method::POST, "", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    own(Method::PUT, "/shop/env/GREETING", Some(json!({"value": "hello"}))).await;
    let shop = ProjectId::parse(made["id"].as_str().unwrap()).unwrap();
    let mut moved = state.env.list(&shop).await.unwrap().remove(0);
    moved.name = EnvName::parse("OTHER").unwrap();
    state.env.set(&shop, moved).await.unwrap();
    own(Method::POST, "/shop/deployments", None).await;
    let claimed = agent(&app, "/v1/agent/claim", json!({"server": "srv_1", "memory_mb": 65_536})).await;
    assert_eq!(claimed, (StatusCode::OK, json!({})));
    let listed = own(Method::GET, "/shop/deployments", None).await;
    assert_eq!(listed[0]["status"], "failed", "{listed}");
    assert!(listed[0].to_string().contains("OTHER"), "{listed}");
}
