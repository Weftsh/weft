//! The port of an app that is kept from listening, whatever else looks for one on its machine.

use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use weft_testkit::TempDir;

use super::*;

/// Far past what an app needs to start on a busy machine: each wait ends as soon as it has.
const WITHIN: Duration = Duration::from_secs(60);

/// The app, ended with the test however that ends.
struct App(Child);

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl App {
    /// `calling_app` as it is in `dir`, on `port`.
    fn on(port: u16, dir: &Path) -> Self {
        let mut app = Command::new("python3");
        app.arg("server.py").current_dir(dir).env("PORT", port.to_string()).stderr(Stdio::null());
        Self(app.spawn().unwrap())
    }

    /// Whether `seen` came to be before the app ended.
    fn until(&mut self, seen: impl Fn() -> bool) -> bool {
        let since = Instant::now();
        while !seen() {
            if self.0.try_wait().unwrap().is_some() {
                return false;
            }
            assert!(since.elapsed() < WITHIN, "the app neither did it nor ended");
            std::thread::sleep(Duration::from_millis(10));
        }
        true
    }
}

/// Another scenario's app once listened on the port of one kept from listening: the agent rightly started that one
/// again on another, and the scenario that kept it waiting failed (CI run 52365254393).
#[test]
fn nobody_else_listens_on_the_port_of_an_app_that_is_kept_from_listening() {
    let dir = TempDir::new("features-deaf");
    for (file, text) in calling_app("admin") {
        std::fs::write(dir.path().join(file), text).unwrap();
    }
    let deaf = dir.path().join(DEAF);
    // Another program may take a free port before the app does: then on another.
    let (mut app, at) = loop {
        std::fs::write(&deaf, "").unwrap();
        let port = weft_testkit::free_port();
        let mut app = App::on(port, dir.path());
        if app.until(|| std::fs::read_to_string(&deaf).unwrap().ends_with('\n')) {
            break (app, SocketAddr::from((Ipv4Addr::LOCALHOST, port)));
        }
    };
    let started = std::fs::read_to_string(&deaf).unwrap();
    assert_eq!(started, format!("{} {}\n", app.0.id(), at.port()), "its process id and its port");
    // As any server and the agent's own look for a free port do: refused already here, it can neither listen nor be sent.
    let another = tokio::net::TcpSocket::new_v4().unwrap();
    another.set_reuseaddr(true).unwrap();
    assert!(another.bind(at).is_err(), "the port of an app that waits is free for another program");
    assert!(TcpStream::connect(at).is_err(), "the app answers while it is kept from it");

    std::fs::remove_file(&deaf).unwrap();
    assert!(app.until(|| TcpStream::connect(at).is_ok()), "the app ended once it was let listen");
}
