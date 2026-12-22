//! The previews wildcard (decision 0101): proved by a DNS-01 value the router hands its agent, which has the control
//! plane publish it, and then serving every preview with no certificate of its own; a router that cannot have it
//! gives each preview one by HTTP-01, and asks again after a wait that grows from 30 seconds.

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;
use weft_adapter_fakes::{ManualClock, TestCa};
use weft_contracts::{AgentAnswer, AgentCommand};
use weft_testkit::TempDir;

use crate::lifecycle::AgentLink;
use crate::serve::tls_tests::https_get;
use crate::{Certificates, RouterState};

const PREVIEW: &str = "feature-cart--shop.preview.test";

/// A preview's static site, with the wildcard offered when `offered`.
fn site(offered: bool) -> TempDir {
    let dir = TempDir::new("router-wildcard");
    let mut routes = json!({"routes": [
        {"host": PREVIEW, "project": "prj_1", "revision": "rev_1", "environment": "preview"}
    ]});
    if offered {
        routes["wildcard"] = json!("*.preview.test");
    }
    std::fs::write(dir.path().join("routes.json"), routes.to_string()).unwrap();
    std::fs::create_dir_all(dir.path().join("builds/prj_1/rev_1")).unwrap();
    std::fs::write(dir.path().join("builds/prj_1/rev_1/index.html"), "<h1>Shop</h1>").unwrap();
    let spec = json!({
        "source": "Detected", "build": {"output_directory": null, "env": {}}, "services": [],
        "redirects": [], "rewrites": [], "headers": [],
        "url_style": {"clean_urls": false, "trailing_slash": null},
        "crons": [], "functions": [], "images": null,
        "branches": {"ignore_command": null, "deployments_enabled": true, "per_branch": {}},
        "warnings": []
    });
    std::fs::write(dir.path().join("builds/prj_1/rev_1.deploy.json"), spec.to_string()).unwrap();
    dir
}

/// The agent beside the router, publishing what it is handed in DNS an authority can ask, as the control plane does.
#[derive(Clone, Default)]
struct Agent(Arc<Published>);

#[derive(Default)]
struct Published {
    said: Mutex<Vec<AgentCommand>>,
    txt: Mutex<BTreeMap<String, Vec<String>>>,
    refusing: AtomicBool,
}

impl Agent {
    /// What it was asked to publish or take back.
    fn said(&self) -> Vec<AgentCommand> {
        let said = self.0.said.lock().unwrap();
        said.iter().filter(|said| !matches!(said, AgentCommand::Hello { .. })).cloned().collect()
    }

    fn txt(&self, name: &str) -> Vec<String> {
        self.0.txt.lock().unwrap().get(name).cloned().unwrap_or_default()
    }
}

impl AgentLink for Agent {
    fn send(
        &self,
        command: AgentCommand,
    ) -> Pin<Box<dyn Future<Output = Result<AgentAnswer, String>> + Send + '_>> {
        Box::pin(async move {
            self.0.said.lock().unwrap().push(command.clone());
            let mut txt = self.0.txt.lock().unwrap();
            Ok(match command {
                AgentCommand::Publish { .. } if self.0.refusing.load(Ordering::SeqCst) => {
                    AgentAnswer::Failed {
                        reason: "the control plane did not take it: not offered".to_owned(),
                    }
                }
                AgentCommand::Publish { name, value } => {
                    txt.entry(name).or_default().push(value);
                    AgentAnswer::Done
                }
                AgentCommand::TakeBack { name, value } => {
                    txt.entry(name).or_default().retain(|kept| *kept != value);
                    AgentAnswer::Done
                }
                AgentCommand::Hello { .. } => AgentAnswer::Hello { frozen: Vec::new() },
                AgentCommand::Freeze { .. } | AgentCommand::Wake { .. } => AgentAnswer::Done,
            })
        })
    }
}

/// An authority that finds what the agent published, as one asking DNS would.
fn authority(agent: &Agent) -> Arc<TestCa> {
    let dns = agent.clone();
    Arc::new(TestCa::new().unwrap().resolving(move |name: String| std::future::ready(dns.txt(&name))))
}

/// A router beside `agent`, which has not answered its hello yet.
fn unheard(
    dir: &TempDir,
    authority: &Arc<TestCa>,
    agent: &Agent,
    clock: &Arc<ManualClock>,
) -> Arc<RouterState> {
    let certificates =
        Certificates::load(dir.path().join("certs"), Arc::clone(authority)).asking_for_any_name();
    let state = RouterState::new(dir.path()).with_clock(Arc::clone(clock)).with_agent(agent.clone());
    Arc::new(state.with_tls(Arc::new(certificates)))
}

/// A router beside `agent`, which has answered its hello.
async fn state(
    dir: &TempDir,
    authority: &Arc<TestCa>,
    agent: &Agent,
    clock: &Arc<ManualClock>,
) -> Arc<RouterState> {
    let state = unheard(dir, authority, agent, clock);
    state.say_hello().await;
    state
}

async fn serve(state: &Arc<RouterState>) -> std::net::SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let certificates = Arc::clone(state.certificates.as_ref().unwrap());
    tokio::spawn(crate::https::serve(listener, Arc::clone(state), certificates));
    address
}

#[tokio::test]
async fn proves_the_wildcard_through_its_agent_and_serves_every_preview_with_it() {
    let (dir, agent, clock) = (site(true), Agent::default(), Arc::new(ManualClock::at(0)));
    let authority = authority(&agent);
    let state = state(&dir, &authority, &agent, &clock).await;
    state.issue_certificates().await;
    assert_eq!(authority.issued(), ["*.preview.test"], "the preview needs no certificate of its own");
    let found = authority.found();
    assert_eq!(
        found.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(),
        ["_acme-challenge.preview.test"]
    );
    let value = found[0].1.clone();
    let name = "_acme-challenge.preview.test".to_owned();
    assert_eq!(
        agent.said(),
        [
            AgentCommand::Publish { name: name.clone(), value: value.clone() },
            AgentCommand::TakeBack { name, value }
        ]
    );
    assert!(agent.txt("_acme-challenge.preview.test").is_empty(), "the value was left up");
    let address = serve(&state).await;
    let answer = https_get(address, PREVIEW, &authority.root_pem()).await.unwrap();
    assert!(answer.starts_with("HTTP/1.1 "), "{answer}");
    assert!(https_get(address, "another--shop.preview.test", &authority.root_pem()).await.is_ok());
    assert!(https_get(address, "shop.test", &authority.root_pem()).await.is_err(), "outside the wildcard");
    state.issue_certificates().await;
    assert_eq!(authority.issued().len(), 1, "asked again for what it has");
}

#[tokio::test]
async fn gives_each_preview_its_own_certificate_until_it_has_the_wildcard() {
    let (dir, agent, clock) = (site(true), Agent::default(), Arc::new(ManualClock::at(0)));
    agent.0.refusing.store(true, Ordering::SeqCst);
    let authority = authority(&agent);
    let state = state(&dir, &authority, &agent, &clock).await;
    state.issue_certificates().await;
    assert_eq!(authority.issued(), [PREVIEW], "by HTTP-01, as any host");
    let address = serve(&state).await;
    assert!(https_get(address, PREVIEW, &authority.root_pem()).await.is_ok());
    // Not asked for again before the wait after its first refusal, 30 seconds.
    clock.advance(Duration::from_secs(29));
    agent.0.refusing.store(false, Ordering::SeqCst);
    state.issue_certificates().await;
    assert_eq!(agent.said().len(), 1);
    clock.advance(Duration::from_secs(1800));
    state.issue_certificates().await;
    assert_eq!(authority.issued(), [PREVIEW, "*.preview.test"]);
}

#[tokio::test]
async fn takes_its_value_back_when_the_authority_does_not_find_it() {
    let (dir, agent, clock) = (site(true), Agent::default(), Arc::new(ManualClock::at(0)));
    // An authority that asks a DNS where nothing is published.
    let authority = Arc::new(TestCa::new().unwrap().resolving(|_| std::future::ready(Vec::new())));
    let state = state(&dir, &authority, &agent, &clock).await;
    state.issue_certificates().await;
    assert!(matches!(agent.said().as_slice(), [AgentCommand::Publish { .. }, AgentCommand::TakeBack { .. }]));
    assert!(agent.txt("_acme-challenge.preview.test").is_empty(), "the value was left up");
    assert_eq!(authority.issued(), [PREVIEW]);
}

#[tokio::test]
async fn asks_for_no_wildcard_the_routing_table_does_not_offer() {
    let (dir, agent, clock) = (site(false), Agent::default(), Arc::new(ManualClock::at(0)));
    let authority = authority(&agent);
    let state = state(&dir, &authority, &agent, &clock).await;
    state.issue_certificates().await;
    assert_eq!(authority.issued(), [PREVIEW]);
    assert!(agent.said().is_empty());
}

#[tokio::test]
async fn keeps_the_wildcard_for_its_next_start() {
    let (dir, agent, clock) = (site(true), Agent::default(), Arc::new(ManualClock::at(0)));
    let state = state(&dir, &authority(&agent), &agent, &clock).await;
    state.issue_certificates().await;
    let restarted = authority(&agent);
    let again = self::state(&dir, &restarted, &agent, &clock).await;
    again.issue_certificates().await;
    assert!(restarted.issued().is_empty(), "{:?}", restarted.issued());
    assert!(again.certificates.as_ref().unwrap().has(PREVIEW));
}

/// Every pass once ordered it again, though the authority issues five of the same in a week.
#[tokio::test]
async fn a_wildcard_that_cannot_be_written_is_served_from_memory_with_no_new_order() {
    let (dir, agent, clock) = (site(true), Agent::default(), Arc::new(ManualClock::at(0)));
    // A file where the folder of certificates goes: nothing can be written there, as on a full disk.
    std::fs::write(dir.path().join("certs"), "").unwrap();
    let authority = authority(&agent);
    let state = state(&dir, &authority, &agent, &clock).await;
    for _ in 0..12 {
        state.issue_certificates().await;
        clock.advance(Duration::from_secs(10));
    }
    assert_eq!(authority.issued(), ["*.preview.test"]);
    assert!(state.certificates.as_ref().unwrap().has(PREVIEW));
}

#[tokio::test]
async fn asks_for_nothing_until_its_agent_has_answered() {
    let (dir, agent, clock) = (site(true), Agent::default(), Arc::new(ManualClock::at(0)));
    let authority = authority(&agent);
    let state = unheard(&dir, &authority, &agent, &clock);
    state.issue_certificates().await;
    // Not the preview's own certificate either: the wildcard proved through the agent covers it.
    assert!(authority.issued().is_empty(), "{:?}", authority.issued());
    state.say_hello().await;
    state.issue_certificates().await;
    assert_eq!(authority.issued(), ["*.preview.test"], "not held for an hour by an agent not there yet");
}
