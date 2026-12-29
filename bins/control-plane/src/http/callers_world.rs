//! What `callers_tests.rs` walks: one control plane in memory with two teams on it, everything of the first team's an
//! operation can name, and everyone who may ask. What is the first team's says so in its name (`acme`), so an answer
//! to anyone else that says any of it is found by reading it.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_adapter_fakes::{
    FakeBuckets, FakeCloud, FakeGitHubApp, FakeHost, FakeServers, FakeStripe, ManualClock,
    MemoryInstallations, MemoryMailer, PLAN_PRICE, TestSshKeys,
};
use weft_application::marketplace::password_context;
use weft_domain::marketplace::{
    Dump, MarketplaceName, MarketplaceService, ServiceStatus, Sha256Hex, TemplateId, WorkEnd,
};
use weft_domain::{
    AccountKind, ClientAccess, CloudKind, Installation, Readable, SESSION_LENGTH, ServiceId, TeamId,
    Timestamp,
};
use weft_ports::{CheckoutState, ImportedProject, InstallationStore, MarketplaceStore};

use super::super::billing::tests::SECRET;
use super::super::oauth_web_tests::let_in_as;
use super::super::router;
use super::super::session_tests::signed_in;
use super::super::team_tests::member_of;
use super::super::tests::{AGENT_TOKEN, State, TOKEN, agent, authed, call, state};
use super::table::Who;
use crate::api_limits::ApiLimits;
use crate::server_lines::ServerLines;

pub(super) struct World {
    pub(super) state: State,
    pub(super) app: Router,
    pub(super) stripe: Arc<FakeStripe>,
    /// The token or session each caller asks with.
    pub(super) held: BTreeMap<Who, String>,
    /// What the control plane named itself, by what the table calls it: `$shop_live`.
    pub(super) named: BTreeMap<String, String>,
    /// How many requests were filled in, for the ones that make a thing of a new name.
    pub(super) filled: Cell<u32>,
}

const ARCHIVE: &str = "a folder, packed";

/// What the server at `SSH_HOST` answers to every command: what it says of itself is all that is read.
const UBUNTU: &str = "x86_64\n--- os-release\nPRETTY_NAME=\"Ubuntu 24.04.1 LTS\"\nVERSION_ID=\"24.04\"\nID=ubuntu\n\
--- weft\nsystemd=yes\nsystemd 255 (255.4-1ubuntu8.18)\nroot=root\nMemTotal:        2014340 kB\n";
pub(super) const SSH_HOST: &str = "203.0.113.20";

/// The state with every vendor an operation needs, each in memory, and no limit on how often anyone asks.
async fn outfitted(stripe: &Arc<FakeStripe>, mailer: &MemoryMailer, clock: &Arc<ManualClock>) -> State {
    let mut state = state().with_stripe(Arc::clone(stripe), SECRET, PLAN_PRICE).with_mailer(mailer.clone());
    state.clock = clock.clone();
    state.abuse.api = ApiLimits { caller: None, team: None, app: None, server: None };
    for kind in CloudKind::ALL {
        state = state.with_cloud(kind, FakeCloud::for_token("provider-token"));
    }
    let buckets = Arc::new(FakeBuckets::default());
    buckets.make("acme-files", "AKIAACME", "acme-bucket-secret");
    buckets.make("acme-backups", "AKIAACME", "acme-backup-secret");
    buckets.make("new-files", "AKIANEW", "new-bucket-secret");
    let vercel = Arc::new(FakeHost::default());
    vercel.add("vercel-token", on_vercel());
    let github = FakeGitHubApp::default();
    github.install(7, "acme", AccountKind::Organization, &[("acme/shop", true), ("acme/blog", true)]);
    let installations = MemoryInstallations::default();
    let (account, kind) = ("acme".to_owned(), AccountKind::Organization);
    installations.link(&Installation { id: 7, account, kind, team: TeamId::first() }).await.unwrap();
    let servers = FakeServers::default();
    servers.add(SSH_HOST, |_, _| (0, UBUNTU.as_bytes().to_vec(), Vec::new()));
    servers.set_password(SSH_HOST, "root", "once");
    state.ssh_keys = Arc::new(TestSshKeys::default());
    state
        .with_buckets(buckets)
        .with_importer(vercel)
        .with_github_app(github, installations)
        .with_shell(servers)
        .with_server_lines(ServerLines::taken_from(tracing::Level::WARN).0)
}

fn on_vercel() -> ImportedProject {
    ImportedProject {
        id: "prj_vercel".to_owned(),
        name: "storefront".to_owned(),
        repo: Some("octo/storefront".to_owned()),
        root_directory: None,
        settings: Vec::new(),
        variables: Vec::new(),
        domains: Vec::new(),
        branch_domains: Vec::new(),
    }
}

/// The first server's call: the one with room for every app.
fn first_server() -> Value {
    json!({"server": "srv_acme1", "memory_mb": 16384, "address": "203.0.113.10"})
}

/// What `token` made by asking for `path`, which it may.
async fn done(app: &Router, token: &str, method: Method, path: &str, body: Value) -> Value {
    let (status, answer) = call(app, method, path, Some(body), Some(token)).await;
    assert!(status.is_success(), "setting the world up: {path} answered {status} {answer}");
    answer
}

pub(super) async fn post(app: &Router, path: &str, body: Value) -> Value {
    done(app, TOKEN, Method::POST, path, body).await
}

fn id_of(answer: &Value) -> String {
    let Some(id) = answer["id"].as_str() else { panic!("no id in {answer}") };
    id.to_owned()
}

pub(super) async fn world() -> World {
    let (stripe, mailer) = (Arc::new(FakeStripe::default()), MemoryMailer::default());
    let clock = Arc::new(ManualClock::at(1_000));
    let state = outfitted(&stripe, &mailer, &clock).await;
    let app = router(state.clone());
    let mut world =
        World { state, app, stripe, held: BTreeMap::new(), named: BTreeMap::new(), filled: Cell::new(0) };
    world.confirm_an_alert_address(&mailer).await;
    // As old as an address must be to be mailed an export; what is made after it is as new as ever.
    clock.advance(SESSION_LENGTH);
    world.connect_servers().await;
    for project in ["shop", "blog"] {
        world.make_project(project).await;
    }
    // With no plan one app at a time may be live. Those that are stay so once it has ended.
    world.pay_for_the_plan().await;
    world.deploy_them().await;
    for plan in world.stripe.subscriptions_for(&TeamId::first()) {
        world.stripe.set_status(&plan.id, "canceled");
    }
    for project in ["shop", "blog"] {
        world.furnish(project).await;
    }
    world.make_what_is_the_teams().await;
    world.make_the_callers().await;
    world
}

impl World {
    fn name(&mut self, name: &str, id: String) {
        self.named.insert(name.to_owned(), id);
    }

    /// Two servers in a connected cloud, both online and one able to hold the edge's address, two of the team's own,
    /// and one connected over SSH that nothing is installed on.
    async fn connect_servers(&mut self) {
        let app = self.app.clone();
        for (provider, most) in [("hetzner", "9"), ("digitalocean", "3")] {
            let account = json!({"provider": provider, "region": "fra1", "max_servers": most, "token": "provider-token"});
            post(&app, "/v1/clouds", account).await;
        }
        for name in ["made", "edge"] {
            let made = post(&app, "/v1/clouds/hetzner/servers", json!({})).await;
            self.name(name, id_of(&made));
        }
        let calls = [
            first_server(),
            json!({"server": "srv_acme2", "memory_mb": 1024, "address": "203.0.113.11"}),
            json!({"server": self.named["edge"], "memory_mb": 2048, "edge_ready": true}),
        ];
        for hello in calls {
            assert_eq!(agent(&app, "/v1/agent/claim", hello).await.0, StatusCode::OK);
        }
        let connected =
            self.state.connect().connect(&TeamId::first(), None, SSH_HOST, None, None, true).await.unwrap();
        self.name("ssh", connected.id.to_string());
    }

    /// A project with a variable in both environments, and a folder uploaded to deploy.
    async fn make_project(&mut self, project: &str) {
        let app = self.app.clone();
        let made = json!({"name": format!("acme-{project}"), "repo": format!("acme/{project}")});
        post(&app, "/v1/projects", made).await;
        let path = format!("/v1/projects/acme-{project}");
        for environment in ["production", "preview"] {
            let value = format!("acme-{project}-{environment}-secret");
            let set = json!({"value": value, "environments": environment, "no_redeploy": true});
            done(&app, TOKEN, Method::PUT, &format!("{path}/env/ACME_KEY"), set).await;
        }
        let sha256 = weft_adapter_crypto::sha256_hex(ARCHIVE.as_bytes());
        let folder = json!({"bytes": ARCHIVE.len().to_string(), "sha256": sha256});
        let upload = post(&app, &format!("{path}/uploads"), folder).await;
        let send = Request::put(upload["url"].as_str().unwrap())
            .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
            .body(Body::from(ARCHIVE))
            .unwrap();
        assert_eq!(app.oneshot(send).await.unwrap().status(), StatusCode::OK);
        self.name(&format!("{project}_upload"), id_of(&upload));
    }

    /// The team pays for the plan at Stripe.
    pub(super) async fn pay_for_the_plan(&self) {
        let checkout = async || post(&self.app, "/v1/billing/checkout", json!({})).await;
        checkout().await;
        let sessions = self.stripe.sessions_for(&TeamId::first());
        for session in sessions.iter().filter(|session| session.state == CheckoutState::Open) {
            self.stripe.pay(&session.id);
        }
        let on = checkout().await;
        assert_eq!(on["on"], json!(true), "{on}");
    }

    /// Production and a preview of each project, built and served by the first server. The keys the builds are given are
    /// the apps' own.
    async fn deploy_them(&mut self) {
        let mut asked = BTreeMap::new();
        for (project, branch, name) in [
            ("shop", "main", "shop_before"),
            ("shop", "main", "shop_live"),
            ("shop", "feature", "shop_preview"),
            ("blog", "main", "blog_live"),
            ("blog", "feature", "blog_preview"),
        ] {
            let path = format!("/v1/projects/acme-{project}/deployments");
            let started = post(&self.app, &path, json!({"branch": branch})).await;
            asked.insert(id_of(&started), name);
            self.name(name, id_of(&started));
        }
        for _ in 0..asked.len() {
            let (_, claimed) = agent(&self.app, "/v1/agent/claim", first_server()).await;
            let job = &claimed["job"];
            let Some(revision) = job["work"]["revision"].as_str() else { panic!("no build: {claimed}") };
            let key = job["work"]["env"]["WEFT_TOKEN"].as_str().unwrap().to_owned();
            match asked[revision] {
                "shop_live" => _ = self.held.insert(Who::App, key),
                "shop_preview" => _ = self.held.insert(Who::PreviewApp, key),
                _ => {}
            }
            let path = format!("/v1/agent/jobs/{}/report", job["id"].as_str().unwrap());
            let report = json!({"server": "srv_acme1", "succeeded": true, "commit": "c".repeat(40)});
            assert_eq!(agent(&self.app, &path, report).await.0, StatusCode::OK);
        }
    }

    /// What a project has once it is served: a run, a bypass token of each scope, a share link and a domain.
    async fn furnish(&mut self, project: &str) {
        let app = self.app.clone();
        let path = format!("/v1/projects/acme-{project}");
        let run = post(&app, &format!("{path}/runs"), json!({"command": "ls"})).await;
        self.name(&format!("{project}_run"), id_of(&run));
        let bypass = post(&app, &format!("{path}/bypass-tokens"), json!({})).await;
        self.name(&format!("{project}_bypass"), id_of(&bypass));
        let live = json!({"scope": "previews-and-production"});
        let live = post(&app, &format!("{path}/bypass-tokens"), live).await;
        self.name(&format!("{project}_live_bypass"), id_of(&live));
        post(&app, &format!("{path}/access/allow"), json!({"who": "share-links"})).await;
        post(&app, &format!("{path}/share"), json!({"branch": "feature"})).await;
        let links = authed(&app, Method::GET, &format!("{path}/share-links"), None).await.1;
        self.name(&format!("{project}_share"), id_of(&links["links"][0]));
        let domain = json!({"domain": format!("www.acme-{project}.com")});
        post(&app, &format!("{path}/domains"), domain).await;
    }

    async fn confirm_an_alert_address(&self, mailer: &MemoryMailer) {
        post(&self.app, "/v1/alerts", json!({"address": "ops@acme.example"})).await;
        let mail = mailer.sent().pop().unwrap().text;
        let link = mail.split_once("/alerts/confirm?token=").unwrap().1;
        let token = link.split_whitespace().next().unwrap();
        self.state.alerts().confirm(token).await.unwrap().expect("a link just mailed confirms its address");
    }

    /// A network and a database blog is in, with a backup; a bucket; a webhook; and a report of abuse.
    async fn make_what_is_the_teams(&mut self) {
        let app = self.app.clone();
        post(&app, "/v1/networks", json!({"name": "acme-net"})).await;
        post(&app, "/v1/networks/acme-net/projects", json!({"project": "acme-blog"})).await;
        self.run_a_database(TeamId::first(), "acme-db").await;
        let service = "/v1/marketplace/services/acme-db";
        done(&app, TOKEN, Method::PUT, &format!("{service}/links/acme-blog"), json!({})).await;
        let bucket = json!({"endpoint": "https://s3.example", "region": "auto", "bucket": "acme-backups",
            "access_key": "AKIAACME", "secret": "acme-backup-secret"});
        done(&app, TOKEN, Method::PUT, &format!("{service}/backup"), bucket).await;
        let backup = id_of(&post(&app, &format!("{service}/backups"), json!({})).await);
        self.backed_up().await;
        self.name("backup", backup);
        let bucket = json!({"endpoint": "https://s3.example", "region": "auto", "bucket": "acme-files",
            "access_key_id": "AKIAACME", "secret_access_key": "acme-bucket-secret"});
        done(&app, TOKEN, Method::PUT, "/v1/storage", bucket).await;
        let hook = json!({"url": "https://hooks.acme.example/weft", "events": ["deploy.succeeded"]});
        self.name("webhook", id_of(&post(&app, "/v1/hooks", hook).await));
        let report = weft_application::RawReport {
            address: "https://www.acme-shop.com/login",
            reason: "phishing",
            details: "It asks for a card.",
            contact: None,
        };
        let report = self.state.abuse_reports().report(report).await.unwrap().unwrap();
        self.name("report", report.id);
    }

    /// The backup acme-db's server was told to make is made.
    pub(super) async fn backed_up(&self) {
        let dump = Dump { bytes: 10, sha256: Sha256Hex::parse(&"a".repeat(64)).unwrap() };
        self.work_ends(WorkEnd::BackedUp(dump)).await;
    }

    /// What acme-db's server was told to do on it ends.
    pub(super) async fn work_ends(&self, end: WorkEnd) {
        let (team, name) = (TeamId::first(), MarketplaceName::parse("acme-db").unwrap());
        let work = self.state.marketplace.find(&team, &name).await.unwrap().unwrap().work.unwrap().id;
        self.state.marketplace().work_ended(&team, "acme-db", &work, end).await.unwrap().unwrap();
    }

    async fn make_the_callers(&mut self) {
        let (app, first) = (self.app.clone(), TeamId::first());
        let other = TeamId::parse("team_other").unwrap();
        self.held.insert(Who::AServer, AGENT_TOKEN.to_owned());
        self.held.insert(Who::Operator, TOKEN.to_owned());
        for (who, project, reach) in [
            (Who::PreviewsAgent, "acme-shop", "previews"),
            (Who::ProductionAgent, "acme-shop", "production"),
            (Who::AgentOfBlog, "acme-blog", "production"),
        ] {
            let made =
                post(&app, "/v1/tokens", json!({"name": "ci", "project": project, "reach": reach})).await;
            self.held.insert(who, made["token"].as_str().unwrap().to_owned());
        }
        self.let_readers_in(&first).await;
        let spare = post(&app, "/v1/tokens", json!({"name": "spare", "project": "acme-shop"})).await;
        self.name("token", id_of(&spare));
        for (who, team, login) in [
            (Who::Member, &first, "acme-ann"),
            (Who::RemovedMember, &first, "acme-gone"),
            (Who::OtherTeam, &other, "bob"),
        ] {
            self.held.insert(who, member_of(&self.state, team.as_str(), login).await);
        }
        self.held.insert(Who::MembersBrowser, signed_in(&self.state, "acme-ann").await);
        self.held.insert(Who::RemovedMembersBrowser, signed_in(&self.state, "acme-gone").await);
        self.state.accounts().remove_member(&first, "acme-gone").await.unwrap();
        self.state.accounts().add_member(&first, "acme-bea").await.unwrap();
        let bob = self.held[&Who::OtherTeam].clone();
        for (path, theirs) in [
            ("/v1/projects", json!({"name": "their-app", "repo": "octo/their-app"})),
            ("/v1/networks", json!({"name": "their-net"})),
        ] {
            done(&app, &bob, Method::POST, path, theirs).await;
        }
        self.run_a_database(other, "their-db").await;
    }

    /// Two MCP clients a member let in to read alone: one every project, one blog.
    async fn let_readers_in(&mut self, team: &TeamId) {
        let blog = self.state.projects().get(team, "acme-blog").await.unwrap().id;
        self.state.accounts().add_member(team, "acme-ann").await.unwrap();
        for (who, reads) in
            [(Who::Reader, Readable::Every), (Who::ReaderOfBlog, Readable::these([blog].into()).unwrap())]
        {
            let token = let_in_as(&self.state, team, "acme-ann", ClientAccess::Read(reads)).await;
            self.held.insert(who, token);
        }
    }

    /// A database of `team`'s, put straight in the store: the catalog lists each as coming soon, and makes none.
    async fn run_a_database(&self, team: TeamId, name: &str) {
        let id = ServiceId::parse(&format!("svc_{}", name.replace('-', ""))).unwrap();
        let sealed_password = self.state.sealer.seal(&format!("{name}-password"), &password_context(&id));
        let service = MarketplaceService {
            id,
            team,
            name: MarketplaceName::parse(name).unwrap(),
            template: TemplateId::parse("neon").unwrap(),
            status: ServiceStatus::Running,
            server: None,
            image: None,
            memory_mb: None,
            port: Some(5432),
            sealed_password,
            links: Default::default(),
            created_at: Timestamp::from_millis(1),
            detail: None,
            work: None,
        };
        self.state.marketplace.create(service).await.unwrap();
    }
}
