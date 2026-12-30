//! What a service's port is to the apps beside it, as `specs/tla/ServicePorts.tla` holds it.

use std::net::{Ipv4Addr, TcpListener};
use std::sync::Arc;
use std::time::Duration;

use weft_adapter_fakes::{ManualClock, MemoryRuntime};
use weft_contracts::{RouteEnvironment, RoutingTable, SERVICE_PORTS_FILE, ServicePorts};
use weft_ports::Runtime;
use weft_testkit::TempDir;
use weft_testkit::runtime::long_running;

use super::*;

const DB: &str = "svc_db";
/// Of 10,000 ports: so many of each of two kinds, chosen with no eye for each other, share about nine.
const MANY: usize = 300;

fn agent(data: &TempDir, runtime: &Arc<MemoryRuntime>) -> Apps {
    let (minute, clock) = (Duration::from_secs(60), Box::new(ManualClock::at(1_000)));
    Apps::new(data.path().to_path_buf(), Box::new(Arc::clone(runtime)), minute, clock)
}

fn told(data: &TempDir) -> ServicePorts {
    serde_json::from_slice(&std::fs::read(data.path().join(SERVICE_PORTS_FILE)).unwrap()).unwrap()
}

/// Ports for services, none of which runs, then for the others, then for more services: none is given twice.
fn shares_none_with(name: &str, others: impl Fn(&Apps) -> Vec<u16>) {
    let data = TempDir::new(name);
    let apps = agent(&data, &Arc::default());
    let services = |of: &str| -> Vec<u16> {
        (0..MANY).map(|n| apps.service_port(&format!("svc_{of}{n}")).unwrap()).collect()
    };
    let all = [services("a"), others(&apps), services("b")].concat();
    assert_eq!(all.iter().collect::<BTreeSet<_>>().len(), all.len(), "a port was given twice");
}

#[test]
fn no_app_has_a_services_port_and_no_service_an_apps() {
    shares_none_with("agent-services-apps", |apps| {
        let claim = |_| apps.claim_port(&BTreeSet::new()).unwrap();
        // They stay claimed: an app that is starting has its port already.
        (0..MANY).map(claim).map(|claim| std::mem::ManuallyDrop::new(claim).port()).collect()
    });
}

#[test]
fn no_caller_port_is_a_services_and_no_services_a_caller_port() {
    shares_none_with("agent-services-callers", |apps| {
        (0..MANY).map(|n| apps.give_caller_port(&format!("rev_{n}")).unwrap()).collect()
    });
}

/// The ports apps reach services on: one for each revision and service.
#[test]
fn no_port_an_app_reaches_a_service_on_is_a_services_own() {
    shares_none_with("agent-services-reached", |apps| {
        let link = |n| RoutedService {
            id: format!("svc_c{n}"),
            name: format!("db-{n}"),
            port: 5432,
            server: "srv_1".to_owned(),
            links: Vec::new(),
            address: None,
        };
        let linked: Vec<RoutedService> = (0..MANY).map(link).collect();
        let app = App { project: "prj_1", revision: "rev_1", environment: RouteEnvironment::Production };
        apps.give_service_ports(app, &linked.iter().collect::<Vec<_>>()).unwrap();
        let given: Vec<u16> = apps.callers.ports().into_iter().collect();
        assert_eq!(given.len(), MANY);
        given
    });
}

/// `ServicePortsMC.must-fail-busy.cfg` and `-leaves`.
#[test]
fn a_service_gets_another_port_only_when_a_program_has_its_own_and_it_does_not_run() {
    let (data, runtime) = (TempDir::new("agent-services-taken"), Arc::new(MemoryRuntime::default()));
    let apps = agent(&data, &runtime);
    let (port, taken) = std::iter::repeat_with(|| {
        apps.service_ports().removed(DB).unwrap();
        let port = apps.service_port(DB).unwrap();
        (port, TcpListener::bind((Ipv4Addr::LOCALHOST, port)))
    })
    .take(5)
    .find_map(|(port, taken)| Some((port, taken.ok()?)))
    .expect("another test takes each port first");
    apps.service_ports().listens(DB).unwrap();
    runtime.start(&long_running(DB, &data)).unwrap();
    assert_eq!(apps.service_port(DB), Ok(port), "it is the one that listens there");
    runtime.exit(DB, Some(1), "");
    runtime.cannot_list(Some("the runtime service is starting"));
    assert_eq!(apps.service_port(DB), Ok(port), "it may run");
    runtime.cannot_list(None);
    let next = apps.service_port(DB).unwrap();
    assert_ne!(next, port);
    assert!(told(&data).ports.is_empty(), "the router is not sent to the other program");
    drop(taken);
    assert_eq!(apps.service_port(DB), Ok(next), "it does not go back");
}

#[test]
fn an_agent_that_starts_leaves_the_file_until_the_runtime_says_what_runs() {
    let (data, runtime) = (TempDir::new("agent-services-start"), Arc::new(MemoryRuntime::default()));
    let before = agent(&data, &runtime);
    for id in [DB, "svc_gone"] {
        before.service_port(id).unwrap();
        before.service_ports().listens(id).unwrap();
    }
    runtime.start(&long_running(DB, &data)).unwrap();
    let table = serde_json::to_vec(&RoutingTable::default()).unwrap();
    std::fs::write(data.path().join("routes.json"), table).unwrap();
    let apps = agent(&data, &runtime);
    runtime.cannot_list(Some("the runtime service is starting"));
    apps.keep_routed(true);
    assert_eq!(told(&data).ports.len(), 2);
    runtime.cannot_list(None);
    apps.keep_routed(true);
    assert_eq!(told(&data).ports.keys().collect::<Vec<_>>(), [DB]);
}
