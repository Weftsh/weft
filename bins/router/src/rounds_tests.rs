//! What the router keeps of each revision, once it is no longer routed.

use std::path::PathBuf;

use serde_json::json;
use weft_adapter_fakes::ManualClock;
use weft_contracts::{AgentAnswer, AgentCommand};
use weft_domain::CanonicalPath;
use weft_testkit::TempDir;

use super::*;
use crate::lifecycle::{Admission, AgentLink};
use crate::page_cache::Key;

/// The agent beside the router, which freezes and wakes whatever it is asked to, and says so.
struct Agent(Arc<Mutex<Vec<String>>>);

impl AgentLink for Agent {
    fn send(
        &self,
        command: AgentCommand,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<AgentAnswer, String>> + Send + '_>> {
        let (said, answer) = match command {
            AgentCommand::Hello { .. } => ("hello".to_owned(), AgentAnswer::Hello { frozen: Vec::new() }),
            AgentCommand::Freeze { app, .. } => (format!("freeze {app}"), AgentAnswer::Done),
            AgentCommand::Wake { app, .. } => (format!("wake {app}"), AgentAnswer::Done),
            other => (format!("{other:?}"), AgentAnswer::Done),
        };
        self.0.lock().unwrap().push(said);
        Box::pin(async move { Ok(answer) })
    }
}

struct Server {
    dir: TempDir,
    state: RouterState,
    clock: Arc<ManualClock>,
    said: Arc<Mutex<Vec<String>>>,
}

impl Server {
    async fn new() -> Self {
        let dir = TempDir::new("router-rounds");
        let (clock, said) = (Arc::new(ManualClock::at(1_000_000)), Arc::default());
        let state =
            RouterState::new(dir.path()).with_clock(Arc::clone(&clock)).with_agent(Agent(Arc::clone(&said)));
        state.lifecycle.as_ref().unwrap().hello().await;
        Self { dir, state, clock, said }
    }

    /// The table routes `revisions` of `prj_shop` and nothing else, and the router has gone round.
    fn routes(&self, revisions: &[&str]) {
        let route = |revision: &&str| json!({"host": format!("{revision}.test"), "project": "prj_shop", "revision": revision, "environment": "preview"});
        let table = json!({"routes": revisions.iter().map(route).collect::<Vec<_>>()});
        crate::whole::write(&self.dir.path().join("routes.json"), table.to_string().as_bytes()).unwrap();
        self.state.report_load(0).unwrap();
    }

    /// A request for `revision`, answered.
    async fn visit(&self, revision: &str) {
        drop(self.admitted(revision).await);
    }

    async fn admitted(&self, revision: &str) -> crate::lifecycle::InFlight {
        let lifecycle = self.state.lifecycle.as_ref().unwrap();
        let clock = Arc::clone(&self.state.clock);
        match lifecycle.admit(&format!("prj_shop/{revision}"), &clock, Duration::from_secs(1)).await {
            Admission::Go(guard) => guard,
            other => panic!("{revision}: {other:?}"),
        }
    }

    fn known(&self) -> Vec<String> {
        self.state.lifecycle.as_ref().unwrap().seen().into_keys().collect()
    }

    fn pages(&self, revision: &str) -> PathBuf {
        self.dir.path().join("page-cache/prj_shop").join(revision)
    }

    fn page(&self, revision: &str) -> PathBuf {
        let path = CanonicalPath::of("/");
        let key = Key {
            name: "index".into(),
            query: String::new(),
            path,
            host: String::new(),
            given: String::new(),
        };
        key.file(&self.pages(revision))
    }
}

/// A preview deployed all day, each deploy taking the place of the one before: every one of them was kept, and
/// written to the report once a second, for as long as the router ran.
#[tokio::test]
async fn keeps_nothing_of_a_revision_that_has_been_gone_a_while() {
    let server = Server::new().await;
    for n in 0..40 {
        let revision = format!("rev_{n}");
        server.routes(&[&revision, "rev_long"]);
        server.visit(&revision).await;
        std::fs::create_dir_all(server.pages(&revision)).unwrap();
        std::fs::write(server.page(&revision), "kept").unwrap();
        let another = server.pages(&revision).join("the-one-rendered");
        server.state.pages.mark(&server.pages(&revision), ("index", ""), &another).await;
        assert!(server.state.pages.marked(&server.page(&revision)));
        server.clock.advance(Duration::from_secs(60));
    }
    assert!(server.known().len() <= 12, "{:?}", server.known());
    let in_use = server.admitted("rev_39").await;
    server.routes(&["rev_long"]);
    for _ in 0..11 {
        server.clock.advance(Duration::from_secs(60));
        server.state.report_load(0).unwrap();
    }
    assert_eq!(server.known(), ["prj_shop/rev_39"], "all but the one a request is still at");
    assert!(!server.state.pages.marked(&server.page("rev_39")));
    assert!(
        !server.page("rev_39").exists(),
        "its answer was stale, and nothing would say so after a rollback to it"
    );
    drop(in_use);
    server.clock.advance(Duration::from_secs(60));
    server.state.report_load(0).unwrap();
    assert!(server.known().is_empty(), "{:?}", server.known());
}

/// A rollback to a preview that slept: taken for a new one, it would be sent a request before it was woken.
#[tokio::test]
async fn a_frozen_app_routed_again_is_still_known_as_frozen_and_woken_first() {
    let server = Server::new().await;
    server.routes(&["rev_1"]);
    server.visit("rev_1").await;
    server.clock.advance(Duration::from_secs(3_600));
    let app = ("prj_shop/rev_1".to_owned(), Some(Duration::from_secs(900)));
    let lifecycle = server.state.lifecycle.as_ref().unwrap();
    lifecycle.freeze_idle(&[app], weft_ports::Clock::now(&*server.clock)).await;
    server.routes(&["rev_2"]);
    server.clock.advance(Duration::from_secs(300));
    server.routes(&["rev_1"]);
    server.visit("rev_1").await;
    assert_eq!(*server.said.lock().unwrap(), ["hello", "freeze prj_shop/rev_1", "wake prj_shop/rev_1"]);
}
