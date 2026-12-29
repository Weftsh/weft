//! An app that calls its team's others is shown the agent's `<data>/calls-hosts` as its `/etc/hosts` (decision 0167):
//! that file and no other, the agent's user's own, reached with no link on the way, and a caller port of the range Weft
//! gives apps. Each way the agent's user could ask for more is tried here.

use std::os::unix::fs::symlink;

use crate::service_wire::{self, Calls, Service};

use super::*;

/// The agent's hosts file in `fixture`'s data folder, the agent's user's, saying `said`.
fn hosts_file(fixture: &Fixture, said: &str) -> PathBuf {
    let hosts = fixture.data().join(crate::CALLS_HOSTS);
    std::fs::write(&hosts, said).unwrap();
    std::os::unix::fs::chown(&hosts, Some(AGENT), Some(AGENT)).unwrap();
    std::fs::set_permissions(&hosts, std::os::unix::fs::PermissionsExt::from_mode(0o644)).unwrap();
    hosts
}

fn calling(id: &str, command: &str, build: &Path, port: u16, hosts: &Path) -> Spec {
    let mut asked = spec(id, command, build);
    asked.calls = Some(Calls { port, hosts: hosts.to_path_buf(), services: Vec::new() });
    asked
}

#[test]
fn shows_an_app_the_agents_hosts_file_as_it_changes() {
    let fixture = Fixture::new(AGENT);
    let build = fixture.build("prj_1", "rev_1", "real");
    let hosts = hosts_file(&fixture, "127.0.0.1 api.internal\n");
    let asked = calling("prj_1.rev_1.web", "cat /etc/hosts", &build, 21901, &hosts);
    assert_eq!(fixture.service().handle(Request::Start(asked)), Answer::Done);
    assert_eq!(printed(fixture.service(), "prj_1.rev_1.web"), "127.0.0.1 api.internal\n");

    let opened =
        fixture.service().allowed.open(&calling("prj_1.rev_1.worker", "true", &build, 21901, &hosts));
    let sources = fixture.service().pins.mount("prj_1.rev_1.worker", opened.unwrap()).unwrap();
    let pinned = sources.hosts.unwrap();
    let mut file = std::fs::OpenOptions::new().write(true).open(&hosts).unwrap();
    std::io::Write::write_all(&mut file, b"127.0.0.1 web.internal\n").unwrap();
    assert_eq!(
        std::fs::read_to_string(&pinned).unwrap(),
        "127.0.0.1 web.internal\n",
        "rewritten in place, it is seen"
    );
    fixture.service().pins.unmount("prj_1.rev_1.worker");
    assert!(!pinned.exists(), "its pin goes with it");
}

#[test]
fn refuses_any_other_file_as_an_apps_hosts() {
    let fixture = Fixture::new(AGENT);
    let build = fixture.build("prj_1", "rev_1", "real");
    let hosts = hosts_file(&fixture, "127.0.0.1 api.internal\n");
    let elsewhere = fixture.data().join("builds/prj_1/rev_1/said");
    let asked = |path: &Path| calling("prj_1.rev_1.web", "true", &build, 21901, path);
    for path in
        [elsewhere.as_path(), Path::new("/etc/shadow"), &fixture.data().join("calls-hosts/../calls-hosts")]
    {
        refused(fixture.service().handle(Request::Start(asked(path))), "is not");
    }
    std::fs::remove_file(&hosts).unwrap();
    symlink("/etc/shadow", &hosts).unwrap();
    // Opened without following, a link is the link itself, which is not a file.
    refused(fixture.service().handle(Request::Start(asked(&hosts))), "is not a file");
    std::fs::remove_file(&hosts).unwrap();
    std::fs::create_dir(&hosts).unwrap();
    std::os::unix::fs::chown(&hosts, Some(AGENT), Some(AGENT)).unwrap();
    refused(fixture.service().handle(Request::Start(asked(&hosts))), "is not a file");
    std::fs::remove_dir(&hosts).unwrap();
    std::fs::write(&hosts, "127.0.0.1 api.internal\n").unwrap();
    refused(fixture.service().handle(Request::Start(asked(&hosts))), "is not the agent's user's");
    assert!(fixture.service().pins.held().is_empty(), "nothing was mounted for a refused process");
}

#[test]
fn refuses_a_caller_port_outside_those_weft_gives_apps() {
    let fixture = Fixture::new(AGENT);
    let build = fixture.build("prj_1", "rev_1", "real");
    let hosts = hosts_file(&fixture, "127.0.0.1 api.internal\n");
    for port in [22, 80, 5432, weft_domain::APP_PORTS.0 - 1, weft_domain::APP_PORTS.1 + 1] {
        let asked = calling("prj_1.rev_1.web", "true", &build, port, &hosts);
        refused(fixture.service().handle(Request::Start(asked)), "is not a port Weft gives an app");
    }
}

/// `asked`, linked to `services`: each the port inside and the one on the server.
fn linked(mut asked: Spec, services: &[(u16, u16)]) -> Spec {
    let services = services.iter().map(|&(inside, on_server)| Service { inside, on_server }).collect();
    asked.calls.as_mut().unwrap().services = services;
    asked
}

#[test]
fn leads_an_app_to_its_service_on_the_port_the_router_listens_on_for_it() {
    let fixture = Fixture::new(AGENT);
    let build = fixture.build("prj_1", "rev_1", "real");
    let hosts = hosts_file(&fixture, "127.0.0.1 shop-db.services.internal\n");
    let on_server = crate::network::attacks::free_app_port();
    let router = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, on_server)).unwrap();
    std::thread::spawn(move || {
        for mut stream in router.incoming().flatten() {
            drop(std::io::Write::write_all(&mut stream, b"postgres\n"));
        }
    });
    let ask = "exec bash -c 'exec 3<>/dev/tcp/shop-db.services.internal/5432; cat <&3'";
    let asked = linked(calling("prj_1.rev_1.web", ask, &build, 21901, &hosts), &[(5432, on_server)]);
    assert_eq!(fixture.service().handle(Request::Start(asked)), Answer::Done);
    assert_eq!(printed(fixture.service(), "prj_1.rev_1.web"), "postgres\n");
}

/// Any other port of the server's loopback would be a way to what listens there: its own Postgres, the agent, SSH.
#[test]
fn refuses_a_service_on_a_port_of_the_servers_that_is_not_an_apps_or_below_1024_inside() {
    let fixture = Fixture::new(AGENT);
    let build = fixture.build("prj_1", "rev_1", "real");
    let hosts = hosts_file(&fixture, "127.0.0.1 shop-db.services.internal\n");
    let (low, high) = weft_domain::APP_PORTS;
    let refusal = |services: &[(u16, u16)], why: &str| {
        let asked = linked(calling("prj_1.rev_1.web", "true", &build, 21901, &hosts), services);
        refused(fixture.service().handle(Request::Start(asked)), why);
    };
    for on_server in [0, 22, 5432, low - 1, high + 1] {
        refusal(&[(5432, on_server)], "is not a port Weft gives an app");
        refusal(&[(6379, low), (5432, on_server)], "is not a port Weft gives an app");
    }
    for inside in [0, 22, 80, 1023] {
        refusal(&[(inside, low)], "is not a port an app reaches a service on");
        refusal(&[(5432, low), (inside, high)], "is not a port an app reaches a service on");
    }
    assert!(fixture.service().pins.held().is_empty(), "nothing was mounted for a refused process");
    let allowed =
        linked(calling("prj_1.rev_1.web", "true", &build, 21901, &hosts), &[(1024, low), (5432, high)]);
    assert!(fixture.service().allowed.open(&allowed).is_ok(), "the ends of both ranges are in them");
}

/// The agent and the service are updated one after the other, so each reads what the release before says.
#[test]
fn reads_and_writes_an_app_with_no_service_as_the_release_before_does() {
    /// `Calls` as the release before had it.
    #[derive(Debug, PartialEq, serde::Deserialize)]
    struct Before {
        port: u16,
        hosts: PathBuf,
    }
    let before = r#"{"port":21901,"hosts":"/var/lib/weft/calls-hosts"}"#;
    let calls: Calls = serde_json::from_str(before).unwrap();
    assert_eq!(calls.services, []);
    assert_eq!(serde_json::to_string(&calls).unwrap(), before, "to the letter");

    let asked = calling("prj_1.rev_1.web", "true", Path::new("/b"), 21901, &calls.hosts);
    let asked = linked(asked, &[(5432, 21902)]);
    let process = asked.clone().process();
    assert_eq!(process.calls.as_ref().unwrap().services[0].on_server, 21902);
    assert_eq!(service_wire::Spec::of(&process), Some(asked.clone()), "nothing is lost on the way");
    let said = serde_json::to_string(&asked.calls).unwrap();
    let read: Before = serde_json::from_str(&said).unwrap();
    assert_eq!(
        read,
        Before { port: 21901, hosts: calls.hosts },
        "a service of before reads past them: {said}"
    );
}
