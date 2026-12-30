//! An app the service runs is in a network of its own (decision 0166), whose forward answers on the server's side as
//! soon as it is made, whether the app listens or not: the agent asks the service whether the app itself listens,
//! inside its network, as it asks its own runtime.

use std::net::{Ipv4Addr, TcpStream};

use weft_ports::Runtime;
use weft_testkit::TempDir;
use weft_testkit::time_that_ran::Limit;

use super::*;
use crate::network::attacks::free_app_port;

#[test]
fn says_whether_an_app_it_runs_listens_inside_its_network() {
    let (runtime, guard) = contract();
    let dir = TempDir::within(&guard.builds, "listening");
    let id = "prj_1.rev_9.web";
    let port = free_app_port();
    let mut spec = weft_testkit::runtime::long_running(id, &dir);
    spec.command = "sleep 2 && exec python3 -m http.server \"$PORT\"".to_owned();
    spec.env.push(("PORT".to_owned(), port.to_string()));
    runtime.start(&spec).unwrap();
    assert!(TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_ok(), "the network's forward answers at once");
    assert_eq!(runtime.listening(id), Some(false), "the app itself does not listen yet");
    let limit = Limit::of(Duration::from_secs(10));
    while runtime.listening(id) != Some(true) {
        assert!(!limit.is_over(), "never seen to listen inside its network");
        std::thread::sleep(Duration::from_millis(50));
    }
    runtime.stop(id).unwrap();
}
