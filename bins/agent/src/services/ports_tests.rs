use std::os::unix::fs::MetadataExt;

use weft_testkit::TempDir;

use super::*;

const DB: &str = "svc_db";

fn given(ports: &Ports, id: &str) -> u16 {
    ports.give(id, &BTreeSet::new(), None).unwrap()
}

/// What the router reads.
fn told(data: &TempDir) -> BTreeMap<String, u16> {
    read(data.path(), SERVICE_PORTS_FILE).unwrap().expect("the router's file does not parse")
}

fn running(id: &str) -> [(String, ProcessStatus); 1] {
    [(id.to_owned(), ProcessStatus::Running)]
}

#[test]
fn a_service_keeps_its_port_also_from_an_agent_that_starts_later() {
    let data = TempDir::new("agent-service-ports");
    let ports = Ports::load(data.path()).unwrap();
    let port = given(&ports, DB);
    let (low, high) = weft_domain::APP_PORTS;
    assert!((low..=high).contains(&port), "{port} is not one the install closes");
    assert_eq!(given(&ports, DB), port);
    assert_eq!(given(&Ports::load(data.path()).unwrap(), DB), port);
    assert!(told(&data).is_empty(), "nobody said that it listens");
}

#[test]
fn no_service_is_given_anothers_port_or_one_that_is_taken() {
    let data = TempDir::new("agent-service-ports-others");
    let ports = Ports::load(data.path()).unwrap();
    let taken: BTreeSet<u16> = (weft_domain::APP_PORTS.0..).step_by(2).take(5_000).collect();
    let all: BTreeSet<u16> =
        (0..500).map(|n| ports.give(&format!("svc_{n}"), &taken, None).unwrap()).collect();
    assert_eq!(all.len(), 500, "two services have one port");
    assert!(all.is_disjoint(&taken));
}

#[test]
fn the_routers_file_names_a_service_from_when_it_listens_until_it_ends() {
    let data = TempDir::new("agent-service-ports-named");
    let ports = Ports::load(data.path()).unwrap();
    let (db, _) = (given(&ports, DB), given(&ports, "svc_starting"));
    ports.listens(DB).unwrap();
    assert_eq!(told(&data), BTreeMap::from([(DB.to_owned(), db)]));
    ports.ended(DB).unwrap();
    assert!(told(&data).is_empty());
    assert_eq!(given(&ports, DB), db, "it is its own while it is stopped");
}

#[test]
fn a_service_that_is_removed_gives_its_port_back() {
    let data = TempDir::new("agent-service-ports-removed");
    let ports = Ports::load(data.path()).unwrap();
    given(&ports, DB);
    ports.listens(DB).unwrap();
    ports.removed(DB).unwrap();
    assert!(ports.all().is_empty() && told(&data).is_empty());
    assert!(Ports::load(data.path()).unwrap().all().is_empty(), "the next agent knows it too");
    ports.removed(DB).unwrap();
}

#[test]
fn an_id_that_is_no_services_gets_no_port() {
    let data = TempDir::new("agent-service-ports-ids");
    std::fs::write(data.path().join(SERVICE_PORTS_FILE), r#"{"ports":{"../etc":20001}}"#).unwrap();
    let ports = Ports::load(data.path()).unwrap();
    for id in ["", "../etc", "prj_1.rev_1.web", "SVC_1"] {
        assert!(ports.give(id, &BTreeSet::new(), None).is_err(), "`{id}`");
        assert!(ports.listens(id).is_err(), "`{id}`");
    }
    assert!(ports.all().is_empty());
}

/// `ServicePortsMC.must-fail-once.cfg`: it may end after the first look, and nobody tells this agent.
#[test]
fn what_an_earlier_agent_named_stays_in_the_file_while_it_runs() {
    let data = TempDir::new("agent-service-ports-found");
    let before = Ports::load(data.path()).unwrap();
    let db = given(&before, DB);
    given(&before, "svc_gone");
    before.listens(DB).unwrap();
    before.listens("svc_gone").unwrap();
    let ports = Ports::load(data.path()).unwrap();
    assert_eq!(told(&data).len(), 2, "nothing is known of either yet");
    for _ in 0..2 {
        ports.settle(&running(DB)).unwrap();
        assert_eq!(told(&data), BTreeMap::from([(DB.to_owned(), db)]));
    }
    let exited = ProcessStatus::Exited { code: Some(1), output_tail: String::new() };
    ports.settle(&[(DB.to_owned(), exited)]).unwrap();
    assert!(told(&data).is_empty());
}

/// `ServicePortsMC.must-fail-trusts.cfg`.
#[test]
fn a_service_that_listens_since_what_runs_was_listed_stays_in_the_file() {
    let data = TempDir::new("agent-service-ports-late");
    let before = Ports::load(data.path()).unwrap();
    given(&before, DB);
    before.listens(DB).unwrap();
    let ports = Ports::load(data.path()).unwrap();
    ports.listens(DB).unwrap();
    ports.settle(&[]).unwrap();
    assert_eq!(told(&data).len(), 1);
}

#[test]
fn the_file_is_written_only_when_it_changes_and_whole_or_not_at_all() {
    let data = TempDir::new("agent-service-ports-written");
    let (ports, file) = (Ports::load(data.path()).unwrap(), data.path().join(SERVICE_PORTS_FILE));
    ports.settle(&[]).unwrap();
    assert!(!file.exists(), "a server with no service has no such file");
    given(&ports, DB);
    ports.listens(DB).unwrap();
    // Each write is a file of its own, put in the place of the last.
    let (written, held) = (|| std::fs::metadata(&file).unwrap().ino(), std::fs::File::open(&file).unwrap());
    let first = written();
    ports.listens(DB).unwrap();
    ports.settle(&running(DB)).unwrap();
    assert_eq!(written(), first);
    let in_the_way = data.path().join(format!(".{SERVICE_PORTS_FILE}.tmp"));
    std::fs::create_dir(&in_the_way).unwrap();
    assert!(ports.ended(DB).unwrap_err().contains(SERVICE_PORTS_FILE));
    assert_eq!((written(), told(&data).len()), (first, 1));
    std::fs::remove_dir(&in_the_way).unwrap();
    ports.settle(&running(DB)).unwrap();
    assert!(told(&data).is_empty(), "the next look writes what could not be written");
    drop(held);
}

#[test]
fn a_routers_file_that_cannot_be_read_is_written_afresh() {
    let data = TempDir::new("agent-service-ports-torn");
    std::fs::write(data.path().join(SERVICE_PORTS_FILE), "{\"por").unwrap();
    Ports::load(data.path()).unwrap().settle(&[]).unwrap();
    assert!(told(&data).is_empty());
}
