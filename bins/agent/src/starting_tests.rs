//! A web process whose port another program takes between the agent choosing it and the app's start.

use std::net::{Ipv4Addr, TcpListener};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use weft_adapter_fakes::MemoryRuntime;
use weft_domain::{AppLimits, ConfigKind, DeploySpec, Service, ServiceKind};
use weft_ports::{ProcessSpec, ProcessStatus, Runtime, RuntimeError, Usage};
use weft_testkit::{TempDir, traced};

/// A runtime whose first start finds its port taken, as the network made for an app does (decision 0166): it listens
/// on the app's port on the server's loopback as the app starts, and cannot when another program took the port after
/// the agent chose it. That program keeps the port; every later start runs, and listens at once.
#[derive(Default)]
struct TakenOnce {
    inner: MemoryRuntime,
    stranger: Mutex<Option<TcpListener>>,
}

fn port_of(spec: &ProcessSpec) -> Option<u16> {
    spec.env.iter().find(|(name, _)| name == "PORT").and_then(|(_, port)| port.parse().ok())
}

impl Runtime for TakenOnce {
    fn start(&self, spec: &ProcessSpec) -> Result<(), RuntimeError> {
        let mut stranger = self.stranger.lock().unwrap_or_else(PoisonError::into_inner);
        if let (None, Some(port)) = (stranger.as_ref(), port_of(spec)) {
            *stranger = Some(TcpListener::bind((Ipv4Addr::LOCALHOST, port)).unwrap());
            let reason = format!("pasta could not make its network: Failed to bind port {port}");
            return Err(RuntimeError::Start { id: spec.id.clone(), reason });
        }
        self.inner.start(spec)
    }

    fn stop(&self, id: &str) -> Result<(), RuntimeError> {
        self.inner.stop(id)
    }

    fn limit(&self, id: &str, limits: AppLimits) -> Result<(), RuntimeError> {
        self.inner.limit(id, limits)
    }

    fn processes(&self) -> Result<Vec<(String, ProcessStatus)>, RuntimeError> {
        self.inner.processes()
    }

    fn output_tail(&self, id: &str) -> String {
        self.inner.output_tail(id)
    }

    fn read_output(&self, id: &str, from: u64) -> (String, u64) {
        self.inner.read_output(id, from)
    }

    fn output_bytes(&self, id: &str) -> Option<u64> {
        self.inner.output_bytes(id)
    }

    fn hand_over(&self) {
        self.inner.hand_over();
    }

    fn usage(&self, id: &str) -> Option<Usage> {
        self.inner.usage(id)
    }

    fn listening(&self, id: &str) -> Option<bool> {
        Some(
            self.inner
                .processes()
                .unwrap()
                .iter()
                .any(|(found, status)| found == id && *status == ProcessStatus::Running),
        )
    }
}

/// The routed revision runs a web process alone.
fn web_only(data: &Path) {
    let mut spec = DeploySpec::empty(ConfigKind::Procfile);
    spec.services.push(Service {
        name: "web".to_owned(),
        command: "node server.js".to_owned(),
        kind: ServiceKind::Web,
    });
    std::fs::write(data.join("builds/prj_1/rev_1.deploy.json"), serde_json::to_vec(&spec).unwrap()).unwrap();
}

#[test]
fn starts_a_web_process_on_another_port_when_a_program_took_its_own_before_its_network_could() {
    let data = TempDir::new("agent-port-taken");
    let runtime = Arc::new(TakenOnce::default());
    let agent = crate::tests::stranded(&data, Arc::clone(&runtime));
    web_only(data.path());
    drop(agent.run_once());
    let id = "prj_1.rev_1.web";
    assert_eq!(runtime.processes().unwrap(), [(id.to_owned(), ProcessStatus::Running)]);
    let taken = runtime.stranger.lock().unwrap().as_ref().map(|held| held.local_addr().unwrap().port());
    let port = runtime.inner.spec(id).as_ref().and_then(port_of);
    assert!(taken.is_some() && port.is_some() && port != taken, "{port:?} after {taken:?}");
}

/// The first line is of the start its port refused, whose words may be the app's; the second of the port alone.
#[test]
fn a_port_another_program_holds_is_a_warning_that_names_the_app_and_the_port_in_fields() {
    let data = TempDir::new("agent-port-taken-said");
    let runtime = Arc::new(TakenOnce::default());
    let agent = crate::tests::stranded(&data, Arc::clone(&runtime));
    web_only(data.path());
    let ((), events) = traced(|| drop(agent.run_once()));
    let port = runtime.stranger.lock().unwrap().as_ref().unwrap().local_addr().unwrap().port().to_string();
    let held: Vec<_> =
        events.iter().filter(|event| event.fields.get("port").is_some_and(|said| *said == port)).collect();
    let [refused, another] = held[..] else { panic!("two lines of the port: {events:?}") };
    for event in [refused, another] {
        assert_eq!(event.level, "WARN");
        for (field, value) in [("project", "prj_1"), ("revision", "rev_1"), ("process", "web")] {
            assert_eq!(event.fields.get(field).map(String::as_str), Some(value), "{field} of {event:?}");
        }
        assert!(!event.fields.contains_key("error"), "an app may have said it: {event:?}");
        for varies in ["prj_1", "rev_1", port.as_str(), "node server.js"] {
            assert!(!event.message().contains(varies), "{varies} is in the message of {event:?}");
        }
    }
    assert!(
        refused.fields.get("reason").is_some_and(|why| why.contains("Failed to bind port")),
        "{refused:?}"
    );
    assert_eq!(another.message(), "another program listens on an app's port: starting it on another");
}
