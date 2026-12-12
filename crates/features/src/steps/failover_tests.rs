//! The scenario's routers are asked as the control plane asks a server's router.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::Duration;

use weft_domain::{CHECK_TIMEOUT, Found};
use weft_ports::UptimeProbe;

use super::ScenarioRouters;

/// A router on 127.0.0.1 that answers its one request `after` it arrives: its port.
fn slow_router(after: Duration) -> u16 {
    let port = weft_testkit::free_port();
    let listener = TcpListener::bind(("127.0.0.1", port)).unwrap();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut head = [0; 1024];
        let _ = stream.read(&mut head);
        std::thread::sleep(after);
        let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
    });
    port
}

#[test]
fn a_router_that_answers_within_the_control_planes_limit_still_answers() {
    // Slower than the 5 s the steps once waited: a full features run beside another at a load of 67 had a router on
    // the runtime every scenario shares answer later than that, which the control plane would have waited for.
    let after = Duration::from_secs(6);
    assert!(after < CHECK_TIMEOUT);
    let port = slow_router(after);
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let found = runtime.block_on(ScenarioRouters::on(Some(port)).check("http://127.0.0.1/"));
    assert!(matches!(found, Found::Answered { status: 404, .. }), "{found:?}");
}
