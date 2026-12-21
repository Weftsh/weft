//! A web process must own the socket it publishes; a stranger on the same port is never routed.

use std::net::TcpListener;
use std::sync::Arc;
use std::time::Duration;

use weft_adapter_fakes::{ManualClock, MemoryRuntime};
use weft_domain::{Service, ServiceKind};
use weft_testkit::TempDir;

use super::{Apps, WantedProcess};

fn web(id: &str) -> WantedProcess {
    let service = Service { name: "web".to_owned(), kind: ServiceKind::Web, command: "npm start".to_owned() };
    WantedProcess { id: id.to_owned(), project: "prj_1".to_owned(), revision: "rev_1".to_owned(), service }
}

/// Two agents on one machine picked the same free port; the other's app listens there and this one's could not:
/// what answers on the port is not this app, and is never published for it.
#[test]
fn never_publishes_a_port_another_program_listens_on() {
    let data = TempDir::new("agent-starting-stranger");
    let runtime = Arc::new(MemoryRuntime::default());
    let apps =
        Apps::new(data.path().to_path_buf(), Box::new(Arc::clone(&runtime)), Duration::from_secs(2), {
            Box::new(ManualClock::at(0))
        });
    let stranger = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = stranger.local_addr().unwrap().port();
    let mut other = std::process::Command::new("sleep").arg("10").spawn().unwrap();
    runtime.set_pids("prj_1.rev_1.web", vec![other.id()]);
    assert!(apps.serving(&web("prj_1.rev_1.web"), port, None).is_err());
    assert!(apps.listening().is_empty(), "published at a port another program listens on");
    // Its own socket, held by its own process, is.
    runtime.set_pids("prj_1.rev_1.web", vec![std::process::id()]);
    assert!(apps.serving(&web("prj_1.rev_1.web"), port, None).is_ok());
    assert_eq!(apps.listening().get("prj_1.rev_1.web").map(|(_, port)| *port), Some(port));
    other.kill().unwrap();
    other.wait().unwrap();
}
