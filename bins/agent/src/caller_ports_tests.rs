use std::net::{Ipv4Addr, TcpListener};
use std::os::unix::fs::MetadataExt;
use std::sync::Arc;

use weft_testkit::TempDir;

use super::*;

/// The router, as far as the agent can tell: it says it listens on every port the agent lists, for the revision
/// listed, once asked.
fn router_listens(data: &Path) {
    let listed: CallerPorts = read(&data.join(CALLERS_FILE)).unwrap_or_default();
    std::fs::write(data.join(CALLERS_HELD_FILE), serde_json::to_vec(&listed).unwrap()).unwrap();
}

fn listed(data: &Path) -> BTreeMap<String, u16> {
    let listed: CallerPorts = read(&data.join(CALLERS_FILE)).unwrap_or_default();
    listed.ports.into_iter().map(|given| (given.revision, given.port)).collect()
}

#[test]
fn gives_a_revision_its_calls_once_the_router_listens_for_them() {
    let data = TempDir::new("agent-callers");
    let callers = Callers::load(data.path());
    let path = data.path().to_path_buf();
    let router = std::thread::spawn(move || {
        while listed(&path).is_empty() {
            std::thread::sleep(Duration::from_millis(10));
        }
        router_listens(&path);
    });
    let calls = callers.calls("rev_1", || callers.give("rev_1", &BTreeSet::new()), || false).unwrap();
    router.join().unwrap();
    assert_eq!(listed(data.path()), BTreeMap::from([("rev_1".to_owned(), calls.port)]));
    assert_eq!(calls.hosts, data.path().join(CALLS_HOSTS));
    let (low, high) = weft_domain::APP_PORTS;
    assert!((low..=high).contains(&calls.port), "a port of Weft's own range: {}", calls.port);
    assert_eq!(
        callers.calls("rev_1", || callers.give("rev_1", &BTreeSet::new()), || false).unwrap(),
        calls,
        "the same port for every process of it"
    );
}

/// `specs/tla/CallerPorts.tla`: an app whose calls the router does not listen for yet, for it, never forwards them, or
/// the router could take them for the app the port was last given to.
#[test]
fn never_gives_a_port_the_router_listens_on_for_another_revision() {
    let data = TempDir::new("agent-callers-other");
    let mut callers = Callers::load(data.path());
    callers.wait_for_the_router(Duration::from_millis(200));
    let port = callers.give("rev_1", &BTreeSet::new()).unwrap();
    let held = CallerPorts {
        ports: vec![CallerPort { port, revision: "rev_old".to_owned() }],
        services: Vec::new(),
    };
    std::fs::write(data.path().join(CALLERS_HELD_FILE), serde_json::to_vec(&held).unwrap()).unwrap();
    let why = callers.calls("rev_1", || callers.give("rev_1", &BTreeSet::new()), || false).unwrap_err();
    assert!(why.contains("did not listen for its calls"), "{why}");
    callers.keep_only(|_| false).unwrap();
    assert!(listed(data.path()).is_empty(), "taken back once nothing of it runs");
    let next = callers.give("rev_2", &BTreeSet::new()).unwrap();
    assert_ne!(next, port, "given again only once the router no longer listens on it");
}

/// The router as it is: it listens on each port listed that it can bind, says which it holds, and tries the rest again
/// a moment later, until `stop`.
fn router_binds(data: &Path, stop: &std::sync::atomic::AtomicBool) {
    let mut held: BTreeMap<(String, u16), TcpListener> = BTreeMap::new();
    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
        for (revision, port) in listed(data) {
            if let (false, Ok(socket)) =
                (held.contains_key(&(revision.clone(), port)), TcpListener::bind((Ipv4Addr::LOCALHOST, port)))
            {
                held.insert((revision, port), socket);
            }
        }
        let ports =
            held.keys().map(|(revision, port)| CallerPort { port: *port, revision: revision.clone() });
        let holding = CallerPorts { ports: ports.collect(), services: Vec::new() };
        std::fs::write(data.join(CALLERS_HELD_FILE), serde_json::to_vec(&holding).unwrap()).unwrap();
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A port something else took between the agent giving it and the router listening on it (another program on the
/// server, or on a machine running many agents another agent's router) is given up for another, so the app still
/// calls the team's other apps rather than starting without, its router trying a port it can never have.
#[test]
fn gives_another_port_when_something_else_takes_the_one_given_before_the_router_listens() {
    let data = TempDir::new("agent-callers-taken-meanwhile");
    let mut callers = Callers::load(data.path());
    callers.wait_for_the_router(Duration::from_millis(500));
    let first = callers.give("rev_1", &BTreeSet::new()).unwrap();
    let other = TcpListener::bind((Ipv4Addr::LOCALHOST, first)).unwrap();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (path, stopping) = (data.path().to_path_buf(), Arc::clone(&stop));
    let router = std::thread::spawn(move || router_binds(&path, &stopping));
    let calls = callers.calls("rev_1", || callers.give("rev_1", &BTreeSet::new()), || false);
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    router.join().unwrap();
    let calls = calls.unwrap();
    assert_ne!(calls.port, first, "not the port something else holds");
    assert_eq!(listed(data.path()), BTreeMap::from([("rev_1".to_owned(), calls.port)]));
    drop(other);
}

/// `CallerPortsMC.must-fail-early.cfg`: a process of the revision goes on calling through the port it was started with,
/// which the next revision given it would be taken for.
#[test]
fn keeps_a_port_something_else_has_while_a_process_calls_through_it() {
    let data = TempDir::new("agent-callers-taken-running");
    let mut callers = Callers::load(data.path());
    callers.wait_for_the_router(Duration::from_millis(100));
    let first = callers.give("rev_1", &BTreeSet::new()).unwrap();
    let _other = TcpListener::bind((Ipv4Addr::LOCALHOST, first));
    let why = callers.calls("rev_1", || callers.give("rev_1", &BTreeSet::new()), || true).unwrap_err();
    assert!(why.contains(&format!("port {first}")), "{why}");
    assert_eq!(listed(data.path()), BTreeMap::from([("rev_1".to_owned(), first)]));
}

/// A router that is not listening at all (stopped, or slow) is no reason to give another port: the port is free, and
/// the app starts without calls as before.
#[test]
fn keeps_the_port_when_the_router_is_only_not_listening() {
    // Under parallel nextest another test may bind the port we gave between `give` and `calls`, which makes `calls`
    // hand out another port (as `gives_another_port_when_something_else_takes_…` covers). Retry until the port stays
    // free for the path this case holds (CI run 50903660740: error named a different port than `first`).
    for attempt in 0..20 {
        let data = TempDir::new(&format!("agent-callers-no-router-{attempt}"));
        let mut callers = Callers::load(data.path());
        callers.wait_for_the_router(Duration::from_millis(100));
        let first = callers.give("rev_1", &BTreeSet::new()).unwrap();
        if !crate::app_ports::free(first) {
            continue;
        }
        let why = callers.calls("rev_1", || callers.give("rev_1", &BTreeSet::new()), || false).unwrap_err();
        if !why.contains(&format!("port {first}")) {
            continue;
        }
        assert_eq!(listed(data.path()), BTreeMap::from([("rev_1".to_owned(), first)]));
        return;
    }
    panic!("could not keep a free caller port across give and calls under parallel load");
}

#[test]
fn never_gives_a_port_an_app_has_or_anything_listens_on() {
    let data = TempDir::new("agent-callers-taken");
    let callers = Callers::load(data.path());
    let busy: Vec<TcpListener> = (0..50)
        .filter_map(|_| crate::app_ports::pick(&BTreeSet::new()).ok())
        .filter_map(|port| TcpListener::bind((Ipv4Addr::LOCALHOST, port)).ok())
        .collect();
    let listening: BTreeSet<u16> = busy.iter().map(|socket| socket.local_addr().unwrap().port()).collect();
    let apps: BTreeSet<u16> = (0..50).filter_map(|_| crate::app_ports::pick(&listening).ok()).collect();
    for n in 0..20 {
        let port = callers.give(&format!("rev_{n}"), &apps).unwrap();
        assert!(!apps.contains(&port) && !listening.contains(&port), "{port}");
    }
    assert_eq!(callers.ports().len(), 20, "each revision a port of its own");
}

#[test]
fn keeps_the_ports_it_gave_for_the_agent_after_it() {
    let data = TempDir::new("agent-callers-kept");
    let port = Callers::load(data.path()).give("rev_1", &BTreeSet::new()).unwrap();
    let next = Callers::load(data.path());
    assert_eq!(
        next.give("rev_1", &BTreeSet::new()).unwrap(),
        port,
        "the router listens on it still, for that app"
    );
}

#[test]
fn names_each_of_the_teams_projects_in_a_file_it_rewrites_in_place() {
    let data = TempDir::new("agent-callers-hosts");
    let callers = Callers::load(data.path());
    let path = callers.name(["api", "web"], []).unwrap();
    let said = std::fs::read_to_string(&path).unwrap();
    assert!(said.ends_with("127.0.0.1 api.internal\n127.0.0.1 web.internal\n"), "{said}");
    assert!(
        said.starts_with(&std::fs::read_to_string("/etc/hosts").unwrap_or_default()),
        "the server's own first"
    );
    let file = std::fs::metadata(&path).unwrap();
    assert_eq!(file.mode() & 0o777, 0o644, "readable by the app's user");
    let inode = file.ino();
    callers.name(["web"], []).unwrap();
    let said = std::fs::read_to_string(&path).unwrap();
    assert!(said.ends_with("internal (Weft, decision 0167)\n127.0.0.1 web.internal\n"), "{said}");
    assert_eq!(
        std::fs::metadata(&path).unwrap().ino(),
        inode,
        "the same file, which a container goes on seeing"
    );
    callers.name(["web", "../etc", "Shop", "-x", "a b"], []).unwrap();
    let said = std::fs::read_to_string(&path).unwrap();
    assert!(
        said.ends_with("decision 0167)\n127.0.0.1 web.internal\n"),
        "only names a project may have: {said}"
    );
}

#[test]
fn writes_its_own_file_never_one_a_link_leads_to() {
    let data = TempDir::new("agent-callers-link");
    let elsewhere = data.path().join("elsewhere");
    std::fs::write(&elsewhere, "kept\n").unwrap();
    std::os::unix::fs::symlink(&elsewhere, data.path().join(CALLS_HOSTS)).unwrap();
    let path = Callers::load(data.path()).name(["api"], []).unwrap();
    assert_eq!(std::fs::read_to_string(&elsewhere).unwrap(), "kept\n");
    assert!(std::fs::symlink_metadata(&path).unwrap().is_file());
}
