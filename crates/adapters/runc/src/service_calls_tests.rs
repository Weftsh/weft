//! An app that calls its team's others is shown the agent's `<data>/calls-hosts` as its `/etc/hosts` (decision 0167):
//! that file and no other, the agent's user's own, reached with no link on the way, and a caller port of the range Weft
//! gives apps. Each way the agent's user could ask for more is tried here.

use std::os::unix::fs::symlink;

use crate::service_wire::Calls;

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
    asked.calls = Some(Calls { port, hosts: hosts.to_path_buf() });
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
