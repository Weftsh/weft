//! A web process must own the socket it publishes; a stranger on the same port is never routed.

use std::net::TcpListener;
use std::sync::Arc;
use std::time::Duration;

use weft_adapter_fakes::{ManualClock, MemoryRuntime};
use weft_domain::{Service, ServiceKind};
use weft_ports::Runtime;
use weft_testkit::TempDir;

use super::{Apps, NotServing, WantedProcess};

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

/// The app ended, and is still to be waited for, while another program answers on its port: it is not published there
/// (`specs/tla/AppPorts.tla`, `OnlyWhereItListens`), also by an agent that is not root and so may not read what the
/// app had open. As root, this passed before too.
#[test]
fn never_publishes_an_app_that_ended_while_another_program_answers_on_its_port() {
    let data = TempDir::new("agent-starting-ended");
    let runtime = Arc::new(MemoryRuntime::default());
    let apps =
        Apps::new(data.path().to_path_buf(), Box::new(Arc::clone(&runtime)), Duration::from_secs(2), {
            Box::new(ManualClock::at(0))
        });
    let stranger = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = stranger.local_addr().unwrap().port();
    let mut app = crate::listener::ended_unwaited();
    let id = "prj_1.rev_1.web";
    runtime.set_pids(id, vec![app.id()]);
    let served = apps.serving(&web(id), port, None);
    assert!(matches!(served, Err(NotServing::Taken(taken)) if taken == port), "{served:?}");
    assert!(apps.listening().is_empty(), "published at a port another program listens on");
    app.wait().unwrap();
}

/// What answered on the port let go of it before the agent read whose socket it was: often its own check that the port
/// was free, which a program another thread was starting held open for a moment. The app is not listening yet, and a
/// visitor sent there is refused (`specs/tla/AppPorts.tla`, `OnlyWhereItListens`): it is waited for.
#[test]
fn waits_for_the_app_when_what_answered_on_its_port_has_let_go_of_it() {
    let data = TempDir::new("agent-starting-let-go");
    let runtime = Arc::new(MemoryRuntime::default());
    let apps =
        Apps::new(data.path().to_path_buf(), Box::new(Arc::clone(&runtime)), Duration::from_millis(400), {
            Box::new(ManualClock::at(0))
        });
    let id = "prj_1.rev_1.web";
    runtime.set_pids(id, vec![std::process::id()]);
    let passing = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = passing.local_addr().unwrap().port();
    runtime.let_go_when_asked_for_pids(passing);
    let served = apps.serving(&web(id), port, None);
    assert!(apps.listening().is_empty(), "published at a port nothing listens on");
    let why = served.unwrap_err().reason(id);
    assert!(why.contains(&format!("did not listen on its PORT ({port})")), "{why}");
}

/// Another program took the port and does not answer on it: the app could not listen there and ended, so it goes on
/// another port (`specs/tla/AppPorts.tla`, `StartsAgain`), as it does where the program answers. One that ended by
/// itself has nobody on its port, and is not tried again.
#[test]
fn an_app_that_ended_as_its_port_was_taken_goes_on_another() {
    let data = TempDir::new("agent-starting-held");
    let runtime = Arc::new(MemoryRuntime::default());
    let apps =
        Apps::new(data.path().to_path_buf(), Box::new(Arc::clone(&runtime)), Duration::from_secs(2), {
            Box::new(ManualClock::at(0))
        });
    let id = "prj_1.rev_1.web";
    let taken = weft_testkit::closed_port();
    let port = taken.address().port();
    let served = |port| {
        runtime.die_on_start(1, "it could not listen");
        runtime.start(&apps.process_spec(&web(id), Some(port)).unwrap()).unwrap();
        apps.serving(&web(id), port, None)
    };
    let on_a_taken_one = served(port);
    assert!(matches!(on_a_taken_one, Err(NotServing::Taken(at)) if at == port), "{on_a_taken_one:?}");
    drop(taken);
    let by_itself = served(port);
    assert!(
        matches!(&by_itself, Err(NotServing::Failed(why)) if why.contains("could not listen")),
        "{by_itself:?}"
    );
}
